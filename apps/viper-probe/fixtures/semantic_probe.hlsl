// NOT YET RUN ON ANY GPU. Designed for an RX 6700 XT (RDNA 2, gfx1031); no result exists.
//
// Semantic probe of the table (crates/larp-shader/vir/table.rs): one compute shader per
// table operation HLSL can reach. Each variant computes one operation on three dwords a
// thread and stores the result's bits.
//
// For each PROBE value n listed in vir/probes.rs (PROBES):
//   1. dxc -T cs_6_6 -E main -D PROBE=n semantic_probe.hlsl -Fo probe_n.dxil
//   2. rga -s dx12 -c gfx1031 --cs-blob probe_n.dxil --isa probe_n.isa
//      The listing MUST show the instruction named beside the case below. If the driver
//      chose another instruction the probe says nothing of the table: record which.
//   3. Run it over the input rows (a, b, c) = every triple the generator prints, 64 rows a
//      group; read back `results`.
//   4. Compare with the table's own answers:
//      VIR_PROBES_DUMP=1 cargo test -p larp-shader vir::tests::the_probes -- --nocapture
//      prints "probe n a b c expected" rows. Any difference is a finding against the
//      table entry (or against the reading of the listing), never fixed by editing the
//      expected value without a source.
// `viper-probe semantic` (apps/viper-probe) does 1, 3 and 4; the listing check, 2, stays by hand.
//
// `precise` keeps the compiler from reassociating or contracting; the listing check is
// what proves it did not. Uniform (scalar-class) probes take their operands from the
// constant buffer so that the compiler may keep them in scalar registers.

ByteAddressBuffer rows : register(t0);
RWByteAddressBuffer results : register(u0);
cbuffer Uniforms : register(b0) { uint ka; uint kb; uint kc; };

#ifndef PROBE
#define PROBE 0
#endif

[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID)
{
    uint a = rows.Load(12 * id.x), b = rows.Load(12 * id.x + 4), c = rows.Load(12 * id.x + 8);
    precise float fa = asfloat(a), fb = asfloat(b), fc = asfloat(c);
    uint r = 0;
#if PROBE == 0   // v_add_f32
    precise float x = fa + fb; r = asuint(x);
#elif PROBE == 1 // v_sub_f32
    precise float x = fa - fb; r = asuint(x);
#elif PROBE == 2 // v_mul_f32
    precise float x = fa * fb; r = asuint(x);
#elif PROBE == 3 // v_fma_f32 (fma is double-only in HLSL: mad under precise may or may not fuse; the listing decides)
    precise float x = mad(fa, fb, fc); r = asuint(x);
#elif PROBE == 4 // v_min_f32
    precise float x = min(fa, fb); r = asuint(x);
#elif PROBE == 5 // v_max_f32
    precise float x = max(fa, fb); r = asuint(x);
#elif PROBE == 6 // v_add_nc_u32
    r = a + b;
#elif PROBE == 7 // v_sub_nc_u32
    r = a - b;
#elif PROBE == 8 // v_mul_lo_u32
    r = a * b;
#elif PROBE == 9 // v_and_b32
    r = a & b;
#elif PROBE == 10 // v_or_b32
    r = a | b;
#elif PROBE == 11 // v_xor_b32
    r = a ^ b;
#elif PROBE == 12 // v_lshlrev_b32 (HLSL masks the amount itself: the listing must show no v_and_b32 before the shift)
    r = b << a;
#elif PROBE == 13 // v_lshrrev_b32
    r = b >> a;
#elif PROBE == 14 // v_ashrrev_i32
    r = (uint)((int)b >> a);
#elif PROBE == 15 // v_min_i32
    r = (uint)min((int)a, (int)b);
#elif PROBE == 16 // v_max_i32
    r = (uint)max((int)a, (int)b);
#elif PROBE == 17 // v_min_u32
    r = min(a, b);
#elif PROBE == 18 // v_max_u32
    r = max(a, b);
#elif PROBE == 19 // v_bfe_u32 (the idiom compilers fold: (a >> b) & ((1 << c) - 1) with b, c masked to 5 bits)
    r = (a >> (b & 31)) & ((1u << (c & 31)) - 1);
#elif PROBE == 20 // v_bfe_i32 (shift left then arithmetic right; only fields inside the dword are expressible)
    { uint o = b & 31, w = c & 31; r = (w == 0 || o + w > 32) ? 0 : (uint)(((int)(a << (32 - o - w))) >> (32 - w)); }
#elif PROBE == 21 // v_cndmask_b32 (with v_cmp_lt_f32 before it)
    r = (fa < fb) ? b : a;
#elif PROBE == 22 // v_cmp_lt_f32
    r = (fa < fb) ? 1 : 0;
#elif PROBE == 23 // v_cmp_neq_f32
    r = (fa != fb) ? 1 : 0;
#elif PROBE == 24 // v_cmp_nge_f32
    r = !(fa >= fb) ? 1 : 0;
#elif PROBE == 25 // v_cmp_lt_u32
    r = (a < b) ? 1 : 0;
#elif PROBE == 26 // v_cmp_gt_i32
    r = ((int)a > (int)b) ? 1 : 0;
#elif PROBE == 27 // v_cvt_f32_i32
    precise float x = (float)(int)a; r = asuint(x);
#elif PROBE == 28 // v_cvt_f32_u32
    precise float x = (float)a; r = asuint(x);
#elif PROBE == 29 // v_cvt_u32_f32
    r = (uint)fa;
#elif PROBE == 30 // v_cvt_i32_f32
    r = (uint)(int)fa;
#elif PROBE == 31 // v_cvt_f16_f32 (rounding, and the high half of the result's register: f32tof16 returns a uint, so the listing must show what the driver does with bits 31:16)
    r = f32tof16(fa);
#elif PROBE == 32 // v_cvt_f32_f16
    r = asuint(f16tof32(a));
#elif PROBE == 33 // v_readfirstlane_b32
    r = WaveReadLaneFirst(a);
#elif PROBE == 34 // v_fmac_f32 (an accumulator: whether the driver ties the destination is its choice)
    precise float x = fc; x = mad(fa, fb, x); r = asuint(x);
#elif PROBE == 35 // v_add_co_ci_u32 (a 64-bit add from two dwords)
    { uint64_t s = (uint64_t)a + (uint64_t)b + (((uint64_t)c + (uint64_t)c) << 31); r = (uint)(s >> 32); }
#elif PROBE == 36 // v_div_fmas_f32 (inside the driver's own division sequence, if it uses one)
    precise float x = fa / fb; r = asuint(x);
#elif PROBE == 40 // s_add_u32 (uniform operands)
    r = ka + kb;
#elif PROBE == 41 // s_and_b32
    r = ka & kb;
#elif PROBE == 42 // s_or_b32
    r = ka | kb;
#elif PROBE == 43 // s_lshl_b32
    r = ka << kb;
#elif PROBE == 44 // s_lshr_b32
    r = ka >> kb;
#elif PROBE == 45 // s_ashr_i32
    r = (uint)((int)ka >> kb);
#elif PROBE == 46 // s_bfe_u32
    r = (ka >> (kb & 31)) & ((1u << (kc & 31)) - 1);
#elif PROBE == 47 // s_cselect_b32
    r = (ka < kb) ? kc : ka;
// Idioms of the legacy product: no HLSL operation is v_mul_legacy_f32. Each of these asks
// whether the driver folds the idiom into it (the listing), and what it then computes.
#elif PROBE == 50 // v_mul_legacy_f32 by idiom `or`
    precise float x = (fa == 0 || fb == 0) ? 0 : fa * fb; r = asuint(x);
#elif PROBE == 51 // v_mul_legacy_f32 by idiom `minabs`
    precise float x = (min(abs(fa), abs(fb)) == 0) ? 0 : fa * fb; r = asuint(x);
#elif PROBE == 52 // v_mul_legacy_f32 by idiom `masked` (not exact: see vir/rules.rs)
    float x = ((fb == 0) ? 0 : fa) * ((fa == 0) ? 0 : fb); r = asuint(x);
#endif
    results.Store(4 * id.x, r);
}
