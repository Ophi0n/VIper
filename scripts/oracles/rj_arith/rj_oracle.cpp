// rj_oracle: AMD rocjitsu's arithmetic library (rj-arith, MIT) as an oracle for VIper.
//
// Reads lines `<opcode> <ieee> <a> <b> <c> <viper>` (words in hex) and prints each line followed
// by rj-arith's result and status, one Wave32 lane per line, all lanes in EXEC. Each opcode calls
// the entry point rocjitsu's rdna2 executor calls for it (lib/rocjitsu/src/rocjitsu/isa/arch/
// amdgpu/generated/rdna2/*_exec.cpp): VOP2 6, VIper's v_mac_legacy_f32, is V_FMAC_LEGACY_F32 there
// and runs rj_arith_v_fma_dx9_zero_f32 with the old destination as C. MODE: nearest-even,
// denormals kept, IEEE as the line says; semantics bit_exact_best_effort.

#include "rj_arith/rj_arith.h"

#include <cstdint>
#include <cstdio>
#include <cstring>

namespace {

constexpr int kLanes = 32;
constexpr uint32_t kExec = 0xffffffffu;

struct Lanes {
  uint32_t d[kLanes], a[kLanes], b[kLanes], c[kLanes];
};

int run(const char *op, uint64_t flags, Lanes &l) {
  uint32_t *d = l.d;
  const uint32_t *a = l.a, *b = l.b, *c = l.c;
  uint32_t status = 0;
  if (!std::strcmp(op, "v_add_f32")) return rj_arith_v_add_f32_w32(flags, kExec, 0, &d, &a, &b, &status);
  if (!std::strcmp(op, "v_sub_f32")) return rj_arith_v_sub_f32_w32(flags, kExec, 0, &d, &a, &b, &status);
  if (!std::strcmp(op, "v_mul_f32")) return rj_arith_v_mul_f32_w32(flags, kExec, 0, &d, &a, &b, &status);
  if (!std::strcmp(op, "v_mul_legacy_f32"))
    return rj_arith_v_mul_legacy_f32_w32(flags, kExec, 0, &d, &a, &b, &status);
  if (!std::strcmp(op, "v_min_f32")) return rj_arith_v_min_f32_w32(flags, kExec, 0, &d, &a, &b, &status);
  if (!std::strcmp(op, "v_max_f32")) return rj_arith_v_max_f32_w32(flags, kExec, 0, &d, &a, &b, &status);
  if (!std::strcmp(op, "v_fma_f32")) return rj_arith_v_fma_f32_w32(flags, kExec, 0, &d, &a, &b, &c, &status);
  if (!std::strcmp(op, "v_fmac_f32")) return rj_arith_v_fma_f32_w32(flags, kExec, 0, &d, &a, &b, &c, &status);
  if (!std::strcmp(op, "v_mac_legacy_f32"))
    return rj_arith_v_fma_dx9_zero_f32_w32(flags, kExec, 0, &d, &a, &b, &c);
  if (!std::strcmp(op, "v_cvt_f32_i32")) return rj_arith_v_cvt_f32_i32_w32_gfx10(flags, kExec, 0, &d, &a);
  if (!std::strcmp(op, "v_cvt_f32_u32")) return rj_arith_v_cvt_f32_u32_w32_gfx10(flags, kExec, 0, &d, &a);
  if (!std::strcmp(op, "v_cvt_i32_f32"))
    return rj_arith_v_cvt_i32_f32_w32_gfx10(flags, kExec, 0, &d, &a, &status);
  if (!std::strcmp(op, "v_cvt_u32_f32"))
    return rj_arith_v_cvt_u32_f32_w32_gfx10(flags, kExec, 0, &d, &a, &status);
  if (!std::strcmp(op, "v_cvt_f16_f32"))
    return rj_arith_v_cvt_f16_f32_w32_gfx10(flags, kExec, 0, &d, &a, &status);
  if (!std::strcmp(op, "v_cvt_f32_f16"))
    return rj_arith_v_cvt_f32_f16_w32_gfx10(flags, kExec, 0, &d, &a, &status);
  return -1;
}

}  // namespace

int main() {
  char line[256], op[64];
  unsigned ieee;
  uint32_t a, b, c, viper;
  while (std::fgets(line, sizeof line, stdin)) {
    if (std::sscanf(line, "%63s %u %x %x %x %x", op, &ieee, &a, &b, &c, &viper) != 6) continue;
    Lanes l{};
    for (int i = 0; i < kLanes; ++i) {
      l.a[i] = a;
      l.b[i] = b;
      l.c[i] = c;
      l.d[i] = c;
    }
    const uint64_t flags = RJ_CPU_BASELINE | RJ_ARITH_SEMANTICS_BIT_EXACT_BEST_EFFORT |
                           (ieee ? RJ_ARITH_FP_IEEE_MODE : 0);
    const int status = run(op, flags, l);
    // rocjitsu's rdna2 executor writes only the low half of v_cvt_f16_f32's destination
    // (destination_bytes 0x3 in generated/rdna2/vop1_exec.cpp); the entry point returns the
    // half zero-extended.
    const uint32_t d = std::strcmp(op, "v_cvt_f16_f32") ? l.d[0] : (c & 0xffff0000u) | (l.d[0] & 0xffffu);
    std::printf("%s %u %08x %08x %08x %08x %08x %d\n", op, ieee, a, b, c, viper, d, status);
  }
  return 0;
}
