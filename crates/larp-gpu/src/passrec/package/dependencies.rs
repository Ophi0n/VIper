use std::collections::{BTreeSet, HashMap};

use larp_shader::gfx10::{Fields, Operand};
use larp_shader::ir::{Program, Reg, Value};
use larp_shader::resource::{self, Resources, Role, Source};
use larp_shader::{Container, FourCC, HwStage, RootParam, RootType, emit, spill, structure};

use super::{Bound, Refused, Root, Stage};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct TitleView {
    byte_offset: u32,
    constant: Option<(u8, u32, u32)>,
}

#[derive(Default)]
pub(crate) struct TitleViews {
    known: BTreeSet<TitleView>,
    unresolved: usize,
    unclassified: usize,
    dynamic_tables: bool,
}

pub(super) fn slots(stage: &Stage, bound: &Bound, slots: &mut Vec<u32>) -> Result<(), Refused> {
    unresolved(stage, bound, slots)?.map_or(Ok(()), Err)
}

pub(super) fn check_feedback(stage: &Stage) -> Result<(), Refused> {
    let views = stage.shader.capture_views.get_or_init(|| discover(stage.shader.container()));
    if views.as_ref().map_err(Clone::clone)?.dynamic_tables {
        // Remapped entries can read different byte ranges through the same physical view.
        return Err("descriptor feedback cannot prove the byte ranges of dynamically indexed remapped tables".into());
    }
    Ok(())
}

pub(super) fn unresolved(stage: &Stage, bound: &Bound, slots: &mut Vec<u32>) -> Result<Option<Refused>, Refused> {
    let translation = stage.translated();
    let shader = &stage.shader;
    if translation.replaced {
        return Err(format!(
            "{shader:?}: title heap dependencies of a replacement are unknown"
        ));
    }
    let views = shader
        .capture_views
        .get_or_init(|| discover(shader.container()));
    let views = views.as_ref().map_err(|why| format!("{shader:?}: {why}"))?;
    let user = stage
        .user_data
        .and_then(|(param, _)| match bound.roots.get(param as usize) {
            Some(Root::Constants(words)) => Some(words.as_slice()),
            _ => None,
        });
    let limits = [emit::view_title_limit(), emit::view_heap_limit()];
    Ok(views
        .add_slots(slots, limits, |slot, dword| {
            let u =
                translation.host.user_data.iter().find(|u| {
                    u.root == RootType::Constants && u.slot == slot && u.dword == dword
                })?;
            user?.get(u.index as usize).copied()
        })
        .err().map(|why| format!("{shader:?}: {why}")))
}

impl TitleViews {
    fn add_slots(
        &self,
        slots: &mut Vec<u32>,
        limits: [u32; 2],
        constant: impl Fn(u8, u32) -> Option<u32>,
    ) -> Result<(), Refused> {
        let mut unbound = 0;
        for view in &self.known {
            let term = match view.constant {
                None => 0,
                Some((slot, dword, shift)) => {
                    let Some(value) = constant(slot, dword) else {
                        unbound += 1;
                        continue;
                    };
                    value.wrapping_shl(shift)
                }
            };
            let slot = term.wrapping_add(view.byte_offset) >> 5;
            slots.push(limits.into_iter().filter(|&n| n != 0).fold(slot, u32::min));
        }
        if self.unresolved != 0 || self.unclassified != 0 || unbound != 0 {
            return Err(format!(
                "unresolved direct title heap dependencies ({} shader-computed descriptor loads, {} unclassified loads, {unbound} unbound root expressions)",
                self.unresolved, self.unclassified
            ));
        }
        Ok(())
    }
}

fn discover(bytes: &[u8]) -> Result<TitleViews, Refused> {
    let container = Container::parse(bytes).map_err(|e| e.to_string())?;
    let dxil = container.part(FourCC::DXIL).ok_or("missing console DXIL")?;
    let native = larp_shader::native_programs(dxil.data)
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|p| {
            matches!(
                p.stage,
                HwStage::Vs | HwStage::Ps | HwStage::Cs | HwStage::Ms
            )
        })
        .ok_or("missing translated native stage")?;
    if !native
        .layout
        .iter()
        .any(|p| p.root == RootType::ResourceHeap)
    {
        return Ok(TitleViews::default());
    }
    let program = spill::build(&native).map_err(|e| e.to_string())?;
    let structure = || structure::structure(&program);
    let lanes = if native.stage == HwStage::Ps {
        structure()
    } else {
        structure::without_live_quads(structure)
    }
    .map_err(|e| e.to_string())?;
    let resources = resource::track(&program, &native.layout, native.stage, Some(&lanes))
        .map_err(|e| e.to_string())?;
    Ok(collect(&native.layout, &program, &resources))
}

fn collect(layout: &[RootParam], program: &Program, resources: &Resources) -> TitleViews {
    // The title heap base is lowered to zero and never appears in host user data.
    // Only the native descriptor provenance distinguishes it from remapped tables.
    let mut loads = BTreeSet::new();
    for desc in resources
        .descriptors
        .iter()
        .filter(|d| d.role == Role::Resource)
    {
        for source in desc.source.leaves() {
            if let Source::Loaded { load, first } | Source::Fetched { load, first } = *source {
                loads.insert((load, first));
            }
        }
    }
    let shifts: HashMap<_, _> = program
        .blocks
        .iter()
        .flat_map(|b| &b.insts)
        .filter_map(|inst| {
            if inst.name() != "s_lshl_b32" {
                return None;
            }
            let Fields::Sop { src, .. } = &inst.fields else {
                return None;
            };
            let [Operand::Scalar { code, .. }, shift] = src.as_slice() else {
                return None;
            };
            let shift = match *shift {
                Operand::Const(n @ 128..=192) => u32::from(n - 128),
                Operand::Literal(n) => n,
                _ => return None,
            };
            Some((
                inst.writes.first()?.1,
                (inst.read(Reg::S(*code))?, shift & 31),
            ))
        })
        .collect();
    let root_constant = |v: Value| {
        let (input, shift) = shifts.get(&v).copied().unwrap_or((v, 0));
        let &(_, param, dword) = resources.params.iter().find(|p| p.0 == input)?;
        let param = layout.get(param)?;
        (param.root == RootType::Constants).then_some((param.slot, dword, shift))
    };
    let mut views = TitleViews {
        dynamic_tables: resources.scalar.iter().any(|(_, addr)| {
            addr.dynamic.is_some() && layout.get(addr.param).is_some_and(|p| p.root == RootType::Table)
        }),
        // A load used only for the size or address encoded by its descriptor need not
        // appear as a descriptor operand. It still may read a view on the host.
        unclassified: resources
            .scalar
            .iter()
            .filter(|(site, addr)| {
                layout
                    .get(addr.param)
                    .is_some_and(|p| p.root == RootType::ResourceHeap)
                    && loads.range((*site, 0)..=(*site, u8::MAX)).next().is_none()
            })
            .count(),
        ..TitleViews::default()
    };
    for (load, first) in loads {
        let Ok(at) = resources
            .scalar
            .binary_search_by_key(&load, |(site, _)| *site)
        else {
            views.unresolved += 1;
            continue;
        };
        let address = resources.scalar[at].1;
        if !layout
            .get(address.param)
            .is_some_and(|p| p.root == RootType::ResourceHeap)
        {
            continue;
        }
        let constant = address.dynamic.and_then(root_constant);
        if address.dynamic.is_some() && constant.is_none() {
            views.unresolved += 1;
        } else {
            views.known.insert(TitleView {
                byte_offset: address.offset.wrapping_add(4 * u32::from(first)),
                constant,
            });
        }
    }
    views
}

#[cfg(test)]
mod tests {
    use super::*;

    const END: u32 = 0xbf81_0000;
    const STORE: [u32; 2] = [0xe070_0000, 0x8002_0000]; // buffer_store_dword v0, off, s[8:11], 0

    fn descriptor(base: u32, term: u32, offset: u32) -> [u32; 2] {
        [0xf408_0200 | base / 2, term << 25 | offset] // s_load_dwordx4 s[8:11]
    }

    fn analyze(code: &[u32], table: RootType) -> TitleViews {
        let layout = [
            (RootType::Constants, 0, 1, 7),
            (table, 2, 2, 8),
            (RootType::ResourceHeap, 4, 1, 9),
        ]
        .map(|(root, user_data, sgprs, slot)| RootParam {
            root,
            user_data,
            sgprs,
            slot,
            table_offset_dwords: 0,
            base_register: 0,
        });
        let bytes: Vec<_> = code.iter().flat_map(|w| w.to_le_bytes()).collect();
        let program = larp_shader::ir::build(&bytes, false, 4).unwrap();
        let st = structure::structure(&program).unwrap();
        let resources = resource::track(&program, &layout, HwStage::Cs, Some(&st)).unwrap();
        collect(&layout, &program, &resources)
    }

    #[test]
    fn title_slots_are_added_alongside_remapped_table_entries() {
        let code = [
            &[0xbe83_0380, 0xbe85_0380][..], // s3 = s5 = 0, high words of heap addresses
            &descriptor(2, 125, 64),
            &STORE,
            &descriptor(4, 125, 96),
            &STORE,
            &[0x8f0c_8500], // s_lshl_b32 s12, s0, 5
            &descriptor(4, 12, 32),
            &STORE,
            &[END],
        ]
        .concat();
        let views = analyze(&code, RootType::Table);
        let mut slots = vec![111]; // Already collected by table remapping.
        views
            .add_slots(&mut slots, [99, 80], |slot, dword| {
                assert_eq!((slot, dword), (7, 0));
                Some(88)
            })
            .unwrap();
        slots.sort_unstable();
        assert_eq!(slots, [3, 80, 111]);
        assert!(
            views
                .add_slots(&mut Vec::new(), [0, 0], |_, _| None)
                .unwrap_err()
                .contains("1 unbound root")
        );
    }

    #[test]
    fn refuses_memory_derived_dependencies_but_keeps_known_slots_for_audit() {
        let code = [
            &[0xbe85_0380][..],
            &descriptor(4, 125, 96),
            &STORE,
            &[0xf400_0301, 125 << 25], // s_load_dword s12, s[2:3], 0 (root buffer contents)
            &descriptor(4, 12, 0),
            &STORE,
            &[END],
        ]
        .concat();
        let views = analyze(&code, RootType::Descriptor);
        let mut slots = Vec::new();
        let refusal = views
            .add_slots(&mut slots, [0, 0], |_, _| None)
            .unwrap_err();
        assert!(
            refusal.contains("1 shader-computed descriptor load"),
            "{refusal}"
        );
        assert_eq!(slots, [3]);
    }

    #[test]
    fn also_checks_title_heap_loads_without_descriptor_operands() {
        let views = analyze(
            &[0xbe85_0380, 0xf40c_0202, 125 << 25 | 64, END],
            RootType::Table,
        );
        let refusal = views
            .add_slots(&mut Vec::new(), [0, 0], |_, _| None)
            .unwrap_err();
        assert!(refusal.contains("1 unclassified load"), "{refusal}");
        let views = analyze(&[END], RootType::Table);
        views
            .add_slots(&mut Vec::new(), [0, 0], |_, _| None)
            .unwrap();
    }
}
