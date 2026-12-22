// RandomX VM - program execution and full hash calculation
// Reference: RandomX src/vm_interpreted.cpp, src/virtual_machine.cpp, src/bytecode_machine.cpp

use super::aes_hash::{fill_aes_1rx4, fill_aes_4rx4, hash_aes_1rx4, hash_and_fill_aes_1rx4};
use super::argon2d::argon2d_cache;
use super::blake2b::{blake2b, blake2b_256, blake2b_512};
use super::blake2gen::Blake2Generator;
use super::dataset::{init_dataset_item, RandomXDataset};
use super::superscalar::{generate_superscalar, randomx_reciprocal, SuperscalarProgram};
use std::sync::Arc;

// ============================================================================
// Constants
// ============================================================================

pub(crate) const RANDOMX_PROGRAM_SIZE: usize = 256; // V1
pub(crate) const RANDOMX_PROGRAM_SIZE_V2: usize = 384;
/// Max program size across versions — sizes all bytecode buffers (upstream does
/// the same: `Instruction programBuffer[RANDOMX_PROGRAM_MAX_SIZE]`).
pub(crate) const RANDOMX_PROGRAM_SIZE_MAX: usize = 384;
const RANDOMX_PROGRAM_ITERATIONS: usize = 2048;
const RANDOMX_PROGRAM_COUNT: usize = 8;
const REGISTERS_COUNT: usize = 8;
const REGISTER_COUNT_FLT: usize = 4;

const SCRATCHPAD_L3_SIZE: usize = 2_097_152;
const SCRATCHPAD_L2_SIZE: usize = 262_144;
const SCRATCHPAD_L1_SIZE: usize = 16_384;

// Masks as byte offsets (matching C++ convention: (count_of_u64s - 1) * 8)
const SCRATCHPAD_L1_MASK: u32 = (SCRATCHPAD_L1_SIZE / 8 - 1) as u32 * 8;
const SCRATCHPAD_L2_MASK: u32 = (SCRATCHPAD_L2_SIZE / 8 - 1) as u32 * 8;
const SCRATCHPAD_L3_MASK: u32 = (SCRATCHPAD_L3_SIZE / 8 - 1) as u32 * 8;
const SCRATCHPAD_L3_MASK64: u32 = (SCRATCHPAD_L3_SIZE / 64 - 1) as u32 * 64;

const CACHE_LINE_SIZE: usize = 64;
const CACHE_LINE_ALIGN_MASK: u32 = 0x7FFFFFC0; // Verified against C++ reference
pub(crate) const DATASET_EXTRA_ITEMS: u64 = 524287;

// Memory-safety invariant for the native-loop JIT (DESIGN §5a C1): the emitted
// dataset read has no runtime bounds check, so the worst-case address must be
// provably inside the allocation. Checked at compile time in every profile —
// a debug_assert would be absent from the shipping miner.
const _: () = assert!(
    (DATASET_EXTRA_ITEMS as usize * CACHE_LINE_SIZE + CACHE_LINE_ALIGN_MASK as usize)
        / CACHE_LINE_SIZE
        < super::dataset::DATASET_ITEM_COUNT,
    "worst-case dataset read would fall outside the allocation"
);

const CONDITION_OFFSET: u32 = 8; // RANDOMX_JUMP_OFFSET
const CONDITION_MASK: u32 = (1 << 8) - 1; // (1 << RANDOMX_JUMP_BITS) - 1
const STORE_L3_CONDITION: u32 = 14;

const MANTISSA_SIZE: u32 = 52;
const EXPONENT_SIZE: u32 = 11;
const MANTISSA_MASK: u64 = (1u64 << MANTISSA_SIZE) - 1;
const EXPONENT_MASK: u64 = (1u64 << EXPONENT_SIZE) - 1;
const EXPONENT_BIAS: u64 = 1023;
const DYNAMIC_EXPONENT_BITS: u32 = 4;
const STATIC_EXPONENT_BITS: u32 = 4;
const CONST_EXPONENT_BITS: u64 = 0x300;
const DYNAMIC_MANTISSA_MASK: u64 = (1u64 << (MANTISSA_SIZE + DYNAMIC_EXPONENT_BITS)) - 1;

// Program structure: entropy[16] (128 bytes) + instructions[program_size] (8 bytes each).
// V1: 2176 bytes, V2: 3200 bytes. C++ layout: entropyBuffer[16] first, then programBuffer[].
const ENTROPY_OFFSET: usize = 0; // entropy at the start
const INSTRUCTIONS_OFFSET: usize = 16 * 8; // 128 bytes after entropy

/// Loop-carried state of `execute_vm_inner`, returned so the native-loop JIT
/// can be differentially tested against the interpreter. `ma`/`mx` are not
/// consumed until the *following* iteration's dataset read, so comparing only
/// the register file and scratchpad cannot detect an ordering error — see
/// DESIGN_JIT_NATIVE_LOOP.md defect D2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct LoopState {
    pub ma: u32,
    pub mx: u32,
    pub sp_addr0: u32,
    pub sp_addr1: u32,
}

/// RandomX algorithm version. `V1` = rx/0 (current mainnet), `V2` = rx/2
/// (Monero HF v17, tevador/RandomX#317). See RANDOMX_V2_SEMANTICS.md.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RxVersion {
    V1,
    V2,
}

impl RxVersion {
    #[inline]
    pub(crate) fn program_size(self) -> usize {
        match self {
            RxVersion::V1 => RANDOMX_PROGRAM_SIZE,
            RxVersion::V2 => RANDOMX_PROGRAM_SIZE_V2,
        }
    }

    #[inline]
    pub(crate) fn program_bytes_size(self) -> usize {
        INSTRUCTIONS_OFFSET + self.program_size() * 8
    }
}

// Opcode frequency ceiling values (cumulative). Use u16 since CEIL_ISTORE = 256.
const CEIL_IADD_RS: u16 = 16;
const CEIL_IADD_M: u16 = CEIL_IADD_RS + 7;   // 23
const CEIL_ISUB_R: u16 = CEIL_IADD_M + 16;    // 39
const CEIL_ISUB_M: u16 = CEIL_ISUB_R + 7;     // 46
const CEIL_IMUL_R: u16 = CEIL_ISUB_M + 16;    // 62
const CEIL_IMUL_M: u16 = CEIL_IMUL_R + 4;     // 66
const CEIL_IMULH_R: u16 = CEIL_IMUL_M + 4;    // 70
const CEIL_IMULH_M: u16 = CEIL_IMULH_R + 1;   // 71
const CEIL_ISMULH_R: u16 = CEIL_IMULH_M + 4;  // 75
const CEIL_ISMULH_M: u16 = CEIL_ISMULH_R + 1;  // 76
const CEIL_IMUL_RCP: u16 = CEIL_ISMULH_M + 8;  // 84
const CEIL_INEG_R: u16 = CEIL_IMUL_RCP + 2;    // 86
const CEIL_IXOR_R: u16 = CEIL_INEG_R + 15;     // 101
const CEIL_IXOR_M: u16 = CEIL_IXOR_R + 5;      // 106
const CEIL_IROR_R: u16 = CEIL_IXOR_M + 8;      // 114
const CEIL_IROL_R: u16 = CEIL_IROR_R + 2;      // 116
const CEIL_ISWAP_R: u16 = CEIL_IROL_R + 4;     // 120
const CEIL_FSWAP_R: u16 = CEIL_ISWAP_R + 4;    // 124
const CEIL_FADD_R: u16 = CEIL_FSWAP_R + 16;    // 140
const CEIL_FADD_M: u16 = CEIL_FADD_R + 5;      // 145
const CEIL_FSUB_R: u16 = CEIL_FADD_M + 16;     // 161
const CEIL_FSUB_M: u16 = CEIL_FSUB_R + 5;      // 166
const CEIL_FSCAL_R: u16 = CEIL_FSUB_M + 6;     // 172
const CEIL_FMUL_R: u16 = CEIL_FSCAL_R + 32;    // 204
const CEIL_FDIV_M: u16 = CEIL_FMUL_R + 4;      // 208
const CEIL_FSQRT_R: u16 = CEIL_FDIV_M + 6;     // 214
const CEIL_CBRANCH: u16 = CEIL_FSQRT_R + 25;   // 239
const CEIL_CFROUND: u16 = CEIL_CBRANCH + 1;     // 240
#[allow(dead_code)] // last ceiling is the implicit fallback; kept to complete the table
const CEIL_ISTORE: u16 = CEIL_CFROUND + 16;     // 256

// ============================================================================
// Instruction types
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum InstructionType {
    IaddRs,
    IaddM,
    IsubR,
    IsubM,
    ImulR,
    ImulM,
    ImulhR,
    ImulhM,
    IsmulhR,
    IsmulhM,
    InegR,
    IxorR,
    IxorM,
    IrorR,
    IrolR,
    IswapR,
    FswapR,
    FaddR,
    FaddM,
    FsubR,
    FsubM,
    FscalR,
    FmulR,
    FdivM,
    FsqrtR,
    Cbranch,
    Cfround,
    Istore,
    Nop,
}

// ============================================================================
// Raw instruction (8 bytes from program buffer)
// ============================================================================

struct RawInstruction {
    opcode: u8,
    dst: u8,
    src: u8,
    mod_: u8,
    imm32: u32,
}

impl RawInstruction {
    fn from_bytes(data: &[u8]) -> Self {
        RawInstruction {
            opcode: data[0],
            dst: data[1],
            src: data[2],
            mod_: data[3],
            imm32: u32::from_le_bytes([data[4], data[5], data[6], data[7]]),
        }
    }

    fn get_mod_mem(&self) -> u32 {
        (self.mod_ % 4) as u32
    }

    fn get_mod_shift(&self) -> u32 {
        ((self.mod_ >> 2) % 4) as u32
    }

    fn get_mod_cond(&self) -> u32 {
        (self.mod_ >> 4) as u32
    }
}

// ============================================================================
// Compiled bytecode instruction
// ============================================================================

pub(crate) struct BytecodeInstruction {
    pub(crate) itype: InstructionType,
    pub(crate) dst: usize,  // register index
    pub(crate) src: usize,  // register index (or 8 for "zero"/immediate)
    pub(crate) imm: u64,
    pub(crate) mem_mask: u32,
    pub(crate) shift: u32,
    pub(crate) target: i16,  // for CBRANCH
    // For FP instructions: dst_is_e indicates whether dst references e[] or f[]
    pub(crate) dst_is_e: bool,
    // For FSWAP: whether dst is in e-register group
    pub(crate) fswap_is_e: bool,
}

impl BytecodeInstruction {
    pub(crate) fn new() -> Self {
        BytecodeInstruction {
            itype: InstructionType::Nop,
            dst: 0,
            src: 0,
            imm: 0,
            mem_mask: 0,
            shift: 0,
            target: 0,
            dst_is_e: false,
            fswap_is_e: false,
        }
    }
}

// ============================================================================
// VM register file
// ============================================================================

#[repr(C)]
pub(crate) struct NativeRegisterFile {
    pub(crate) r: [u64; REGISTERS_COUNT],
    pub(crate) f: [(f64, f64); REGISTER_COUNT_FLT],
    pub(crate) e: [(f64, f64); REGISTER_COUNT_FLT],
    pub(crate) a: [(f64, f64); REGISTER_COUNT_FLT],
}

impl NativeRegisterFile {
    pub(crate) fn new() -> Self {
        NativeRegisterFile {
            r: [0u64; REGISTERS_COUNT],
            f: [(0.0, 0.0); REGISTER_COUNT_FLT],
            e: [(0.0, 0.0); REGISTER_COUNT_FLT],
            a: [(0.0, 0.0); REGISTER_COUNT_FLT],
        }
    }

    /// Unchecked register access — indices are always < 8 (masked during compilation).
    #[inline(always)]
    unsafe fn r(&self, i: usize) -> u64 { unsafe {
        *self.r.get_unchecked(i)
    }}
    #[inline(always)]
    unsafe fn r_mut(&mut self, i: usize) -> &mut u64 { unsafe {
        self.r.get_unchecked_mut(i)
    }}
    #[inline(always)]
    unsafe fn f(&self, i: usize) -> (f64, f64) { unsafe {
        *self.f.get_unchecked(i)
    }}
    #[inline(always)]
    unsafe fn f_mut(&mut self, i: usize) -> &mut (f64, f64) { unsafe {
        self.f.get_unchecked_mut(i)
    }}
    #[inline(always)]
    unsafe fn e(&self, i: usize) -> (f64, f64) { unsafe {
        *self.e.get_unchecked(i)
    }}
    #[inline(always)]
    unsafe fn e_mut(&mut self, i: usize) -> &mut (f64, f64) { unsafe {
        self.e.get_unchecked_mut(i)
    }}
    #[inline(always)]
    unsafe fn a(&self, i: usize) -> (f64, f64) { unsafe {
        *self.a.get_unchecked(i)
    }}
}

#[repr(C)]
pub(crate) struct ProgramConfiguration {
    pub(crate) e_mask: [u64; 2],
    pub(crate) read_reg0: usize,
    pub(crate) read_reg1: usize,
    pub(crate) read_reg2: usize,
    pub(crate) read_reg3: usize,
}

// ============================================================================
// Helper functions
// ============================================================================

#[inline(always)]
fn sign_extend_2s_compl(x: u32) -> u64 {
    x as i32 as i64 as u64
}

#[inline(always)]
fn load64(scratchpad: &[u8], offset: usize) -> u64 {
    // Safety: callers always mask offset to be within scratchpad bounds
    // (SCRATCHPAD_L1/L2/L3_MASK ensures offset + 8 <= SCRATCHPAD_L3_SIZE)
    unsafe {
        (scratchpad.as_ptr().add(offset) as *const u64).read_unaligned()
    }
}

#[inline(always)]
fn store64(scratchpad: &mut [u8], offset: usize, val: u64) {
    unsafe {
        (scratchpad.as_mut_ptr().add(offset) as *mut u64).write_unaligned(val);
    }
}

#[inline(always)]
fn mulh(a: u64, b: u64) -> u64 {
    ((a as u128 * b as u128) >> 64) as u64
}

#[inline(always)]
fn smulh(a: i64, b: i64) -> u64 {
    ((a as i128 * b as i128) >> 64) as u64
}

#[inline(always)]
fn rotr64(val: u64, count: u64) -> u64 {
    val.rotate_right((count & 63) as u32)
}

#[inline(always)]
fn rotl64(val: u64, count: u64) -> u64 {
    val.rotate_left((count & 63) as u32)
}

/// Check if x is 0 or a power of 2
#[inline(always)]
fn is_zero_or_power_of_2(x: u64) -> bool {
    (x & x.wrapping_sub(1)) == 0
}

// RandomX MXCSR default: FTZ=1, DAZ=1, all exceptions masked, round-to-nearest
#[cfg(target_arch = "x86_64")]
const RX_MXCSR_DEFAULT: u32 = 0x9FC0;

/// Set hardware FP state for RandomX (FTZ, DAZ, exception masks, rounding mode).
///
/// `_mm_setcsr`/`_mm_getcsr` are deprecated in favour of inline assembly, but
/// the whole MXCSR word — not just the rounding bits — is consensus-relevant
/// here (FTZ and DAZ change results), so the allowance is preferred over
/// hand-rolled asm on a path no Apple Silicon build ever executes.
#[cfg(target_arch = "x86_64")]
#[allow(deprecated)]
fn set_rounding_mode(mode: u32) {
    unsafe {
        core::arch::x86_64::_mm_setcsr(RX_MXCSR_DEFAULT | ((mode & 3) << 13));
    }
}

#[cfg(target_arch = "x86_64")]
#[allow(deprecated)]
fn save_rounding_mode() -> u32 {
    unsafe { core::arch::x86_64::_mm_getcsr() }
}

#[cfg(target_arch = "x86_64")]
#[allow(deprecated)]
fn restore_rounding_mode(saved: u32) {
    unsafe { core::arch::x86_64::_mm_setcsr(saved); }
}

#[cfg(target_arch = "aarch64")]
fn set_rounding_mode(mode: u32) {
    // ARM FPCR: bit 24 = FZ (flush to zero), bits [23:22] = RMode
    // RandomX RMode mapping: 0=nearest→00, 1=down→10, 2=up→01, 3=truncate→11
    let arm_mode: u64 = match mode & 3 {
        0 => 0,
        1 => 2,
        2 => 1,
        3 => 3,
        _ => unreachable!(),
    };
    unsafe {
        let fpcr: u64;
        core::arch::asm!("mrs {}, fpcr", out(reg) fpcr);
        // Set FZ=1 (bit 24) and RMode (bits 23:22)
        let new_fpcr = (fpcr & !(0x7u64 << 22)) | (1u64 << 24) | (arm_mode << 22);
        core::arch::asm!("msr fpcr, {}", in(reg) new_fpcr);
    }
}

#[cfg(target_arch = "aarch64")]
fn save_rounding_mode() -> u32 {
    let fpcr: u64;
    unsafe { core::arch::asm!("mrs {}, fpcr", out(reg) fpcr); }
    fpcr as u32
}

#[cfg(target_arch = "aarch64")]
fn restore_rounding_mode(saved: u32) {
    unsafe {
        let fpcr = saved as u64;
        core::arch::asm!("msr fpcr, {}", in(reg) fpcr);
    }
}

/// Convert i32 pair from scratchpad to (f64, f64)
/// Reads 8 bytes: first 4 as i32 -> f64 (lo), next 4 as i32 -> f64 (hi)
#[inline(always)]
fn cvt_packed_int_vec_f128(scratchpad: &[u8], offset: usize) -> (f64, f64) {
    unsafe {
        let lo_i32 = (scratchpad.as_ptr().add(offset) as *const i32).read_unaligned();
        let hi_i32 = (scratchpad.as_ptr().add(offset + 4) as *const i32).read_unaligned();
        (lo_i32 as f64, hi_i32 as f64)
    }
}

/// Get small positive float bits from entropy value
fn get_small_positive_float_bits(entropy: u64) -> u64 {
    let exponent = entropy >> 59; // 0..31
    let mantissa = entropy & MANTISSA_MASK;
    let mut exp = exponent.wrapping_add(EXPONENT_BIAS);
    exp &= EXPONENT_MASK;
    exp <<= MANTISSA_SIZE;
    exp | mantissa
}

/// Get static exponent from entropy
fn get_static_exponent(entropy: u64) -> u64 {
    let mut exponent = CONST_EXPONENT_BITS;
    exponent |= (entropy >> (64 - STATIC_EXPONENT_BITS)) << DYNAMIC_EXPONENT_BITS;
    exponent <<= MANTISSA_SIZE;
    exponent
}

/// Get float mask for e-register masking
fn get_float_mask(entropy: u64) -> u64 {
    let mask22bit = (1u64 << 22) - 1;
    (entropy & mask22bit) | get_static_exponent(entropy)
}

/// Apply mantissa/exponent mask to a (f64, f64) pair
#[inline(always)]
fn mask_register_exponent_mantissa(config: &ProgramConfiguration, x: (f64, f64)) -> (f64, f64) {
    let lo_bits = f64::to_bits(x.0);
    let hi_bits = f64::to_bits(x.1);
    let lo_masked = (lo_bits & DYNAMIC_MANTISSA_MASK) | config.e_mask[0];
    let hi_masked = (hi_bits & DYNAMIC_MANTISSA_MASK) | config.e_mask[1];
    (f64::from_bits(lo_masked), f64::from_bits(hi_masked))
}

/// XOR two (f64, f64) pairs at bit level
#[inline(always)]
fn xor_f128(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (
        f64::from_bits(f64::to_bits(a.0) ^ f64::to_bits(b.0)),
        f64::from_bits(f64::to_bits(a.1) ^ f64::to_bits(b.1)),
    )
}

/// (f64, f64) pair -> 16 raw little-endian bytes (lo lane first), bit-exact.
#[inline(always)]
fn f128_to_bytes(v: (f64, f64)) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&v.0.to_bits().to_le_bytes());
    b[8..].copy_from_slice(&v.1.to_bits().to_le_bytes());
    b
}

/// 16 raw bytes -> (f64, f64) pair, bit-exact (values may be NaN/Inf patterns).
#[inline(always)]
fn bytes_to_f128(b: [u8; 16]) -> (f64, f64) {
    (
        f64::from_bits(u64::from_le_bytes(b[..8].try_into().unwrap())),
        f64::from_bits(u64::from_le_bytes(b[8..].try_into().unwrap())),
    )
}

/// RandomX v2 F/E mix on the register file (RANDOMX_V2_SEMANTICS.md §3):
/// 4 single AES rounds per f-register keyed by the live e-registers, which are
/// themselves unchanged. Round-trips through raw bytes so NaN/Inf bit patterns
/// survive exactly (the mixed f's are arbitrary 128-bit values).
fn aes_mix_f_e(nreg: &mut NativeRegisterFile) {
    let mut f = [[0u8; 16]; REGISTER_COUNT_FLT];
    let mut e = [[0u8; 16]; REGISTER_COUNT_FLT];
    for i in 0..REGISTER_COUNT_FLT {
        f[i] = f128_to_bytes(nreg.f[i]);
        e[i] = f128_to_bytes(nreg.e[i]);
    }
    super::aes_hash::aes_mix_fe(&mut f, &e);
    for i in 0..REGISTER_COUNT_FLT {
        nreg.f[i] = bytes_to_f128(f[i]);
    }
}

/// Swap lo and hi of an f128 pair
#[inline(always)]
fn swap_f128(a: (f64, f64)) -> (f64, f64) {
    (a.1, a.0)
}

/// Store (f64, f64) to scratchpad at offset
#[inline(always)]
fn store_f128(scratchpad: &mut [u8], offset: usize, val: (f64, f64)) {
    unsafe {
        (scratchpad.as_mut_ptr().add(offset) as *mut u64).write_unaligned(f64::to_bits(val.0));
        (scratchpad.as_mut_ptr().add(offset + 8) as *mut u64).write_unaligned(f64::to_bits(val.1));
    }
}

/// Serialize the register file to 256 bytes (little-endian) for Blake2b
fn serialize_register_file(nreg: &NativeRegisterFile) -> [u8; 256] {
    let mut out = [0u8; 256];
    // r[0..7]: 8 x u64 = 64 bytes
    for i in 0..REGISTERS_COUNT {
        out[i * 8..(i + 1) * 8].copy_from_slice(&nreg.r[i].to_le_bytes());
    }
    // f[0..3]: 4 x (f64, f64) = 64 bytes
    for i in 0..REGISTER_COUNT_FLT {
        let off = 64 + i * 16;
        out[off..off + 8].copy_from_slice(&f64::to_bits(nreg.f[i].0).to_le_bytes());
        out[off + 8..off + 16].copy_from_slice(&f64::to_bits(nreg.f[i].1).to_le_bytes());
    }
    // e[0..3]: 4 x (f64, f64) = 64 bytes
    for i in 0..REGISTER_COUNT_FLT {
        let off = 128 + i * 16;
        out[off..off + 8].copy_from_slice(&f64::to_bits(nreg.e[i].0).to_le_bytes());
        out[off + 8..off + 16].copy_from_slice(&f64::to_bits(nreg.e[i].1).to_le_bytes());
    }
    // a[0..3]: 4 x (f64, f64) = 64 bytes
    for i in 0..REGISTER_COUNT_FLT {
        let off = 192 + i * 16;
        out[off..off + 8].copy_from_slice(&f64::to_bits(nreg.a[i].0).to_le_bytes());
        out[off + 8..off + 16].copy_from_slice(&f64::to_bits(nreg.a[i].1).to_le_bytes());
    }
    out
}

// ============================================================================
// Program compilation (opcode -> bytecode)
// ============================================================================

pub(crate) fn compile_program(
    program_bytes: &[u8], // raw program bytes (instructions start at offset 128)
    register_usage: &mut [i32; REGISTERS_COUNT],
    bytecode: &mut [BytecodeInstruction; RANDOMX_PROGRAM_SIZE_MAX],
    program_size: usize, // RxVersion::program_size(); entries beyond it are left stale
) {
    debug_assert!(program_size <= RANDOMX_PROGRAM_SIZE_MAX);
    for r in register_usage.iter_mut() {
        *r = -1;
    }

    for i in 0..program_size {
        let instr_offset = INSTRUCTIONS_OFFSET + i * 8; // instructions after entropy
        let instr = RawInstruction::from_bytes(&program_bytes[instr_offset..instr_offset + 8]);
        let ibc = &mut bytecode[i];
        *ibc = BytecodeInstruction::new();

        let opcode = instr.opcode as u16;

        if opcode < CEIL_IADD_RS {
            let dst = (instr.dst % 8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::IaddRs;
            ibc.dst = dst;
            ibc.src = src;
            ibc.shift = instr.get_mod_shift();
            if dst == 5 {
                // RegisterNeedsDisplacement
                ibc.imm = sign_extend_2s_compl(instr.imm32);
            } else {
                ibc.imm = 0;
            }
            register_usage[dst] = i as i32;
        } else if opcode < CEIL_IADD_M {
            let dst = (instr.dst % 8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::IaddM;
            ibc.dst = dst;
            ibc.imm = sign_extend_2s_compl(instr.imm32);
            if src != dst {
                ibc.src = src;
                ibc.mem_mask = if instr.get_mod_mem() != 0 {
                    SCRATCHPAD_L1_MASK
                } else {
                    SCRATCHPAD_L2_MASK
                };
            } else {
                ibc.src = 8; // zero
                ibc.mem_mask = SCRATCHPAD_L3_MASK;
            }
            register_usage[dst] = i as i32;
        } else if opcode < CEIL_ISUB_R {
            let dst = (instr.dst % 8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::IsubR;
            ibc.dst = dst;
            if src != dst {
                ibc.src = src;
            } else {
                ibc.src = 8; // use imm
                ibc.imm = sign_extend_2s_compl(instr.imm32);
            }
            register_usage[dst] = i as i32;
        } else if opcode < CEIL_ISUB_M {
            let dst = (instr.dst % 8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::IsubM;
            ibc.dst = dst;
            ibc.imm = sign_extend_2s_compl(instr.imm32);
            if src != dst {
                ibc.src = src;
                ibc.mem_mask = if instr.get_mod_mem() != 0 {
                    SCRATCHPAD_L1_MASK
                } else {
                    SCRATCHPAD_L2_MASK
                };
            } else {
                ibc.src = 8;
                ibc.mem_mask = SCRATCHPAD_L3_MASK;
            }
            register_usage[dst] = i as i32;
        } else if opcode < CEIL_IMUL_R {
            let dst = (instr.dst % 8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::ImulR;
            ibc.dst = dst;
            if src != dst {
                ibc.src = src;
            } else {
                ibc.src = 8;
                ibc.imm = sign_extend_2s_compl(instr.imm32);
            }
            register_usage[dst] = i as i32;
        } else if opcode < CEIL_IMUL_M {
            let dst = (instr.dst % 8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::ImulM;
            ibc.dst = dst;
            ibc.imm = sign_extend_2s_compl(instr.imm32);
            if src != dst {
                ibc.src = src;
                ibc.mem_mask = if instr.get_mod_mem() != 0 {
                    SCRATCHPAD_L1_MASK
                } else {
                    SCRATCHPAD_L2_MASK
                };
            } else {
                ibc.src = 8;
                ibc.mem_mask = SCRATCHPAD_L3_MASK;
            }
            register_usage[dst] = i as i32;
        } else if opcode < CEIL_IMULH_R {
            let dst = (instr.dst % 8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::ImulhR;
            ibc.dst = dst;
            ibc.src = src;
            register_usage[dst] = i as i32;
        } else if opcode < CEIL_IMULH_M {
            let dst = (instr.dst % 8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::ImulhM;
            ibc.dst = dst;
            ibc.imm = sign_extend_2s_compl(instr.imm32);
            if src != dst {
                ibc.src = src;
                ibc.mem_mask = if instr.get_mod_mem() != 0 {
                    SCRATCHPAD_L1_MASK
                } else {
                    SCRATCHPAD_L2_MASK
                };
            } else {
                ibc.src = 8;
                ibc.mem_mask = SCRATCHPAD_L3_MASK;
            }
            register_usage[dst] = i as i32;
        } else if opcode < CEIL_ISMULH_R {
            let dst = (instr.dst % 8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::IsmulhR;
            ibc.dst = dst;
            ibc.src = src;
            register_usage[dst] = i as i32;
        } else if opcode < CEIL_ISMULH_M {
            let dst = (instr.dst % 8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::IsmulhM;
            ibc.dst = dst;
            ibc.imm = sign_extend_2s_compl(instr.imm32);
            if src != dst {
                ibc.src = src;
                ibc.mem_mask = if instr.get_mod_mem() != 0 {
                    SCRATCHPAD_L1_MASK
                } else {
                    SCRATCHPAD_L2_MASK
                };
            } else {
                ibc.src = 8;
                ibc.mem_mask = SCRATCHPAD_L3_MASK;
            }
            register_usage[dst] = i as i32;
        } else if opcode < CEIL_IMUL_RCP {
            let divisor = instr.imm32;
            if !is_zero_or_power_of_2(divisor as u64) {
                let dst = (instr.dst % 8) as usize;
                ibc.itype = InstructionType::ImulR;
                ibc.dst = dst;
                ibc.src = 8; // use imm
                ibc.imm = randomx_reciprocal(divisor);
                register_usage[dst] = i as i32;
            } else {
                ibc.itype = InstructionType::Nop;
            }
        } else if opcode < CEIL_INEG_R {
            let dst = (instr.dst % 8) as usize;
            ibc.itype = InstructionType::InegR;
            ibc.dst = dst;
            register_usage[dst] = i as i32;
        } else if opcode < CEIL_IXOR_R {
            let dst = (instr.dst % 8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::IxorR;
            ibc.dst = dst;
            if src != dst {
                ibc.src = src;
            } else {
                ibc.src = 8;
                ibc.imm = sign_extend_2s_compl(instr.imm32);
            }
            register_usage[dst] = i as i32;
        } else if opcode < CEIL_IXOR_M {
            let dst = (instr.dst % 8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::IxorM;
            ibc.dst = dst;
            ibc.imm = sign_extend_2s_compl(instr.imm32);
            if src != dst {
                ibc.src = src;
                ibc.mem_mask = if instr.get_mod_mem() != 0 {
                    SCRATCHPAD_L1_MASK
                } else {
                    SCRATCHPAD_L2_MASK
                };
            } else {
                ibc.src = 8;
                ibc.mem_mask = SCRATCHPAD_L3_MASK;
            }
            register_usage[dst] = i as i32;
        } else if opcode < CEIL_IROR_R {
            let dst = (instr.dst % 8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::IrorR;
            ibc.dst = dst;
            if src != dst {
                ibc.src = src;
            } else {
                ibc.src = 8;
                ibc.imm = instr.imm32 as u64;
            }
            register_usage[dst] = i as i32;
        } else if opcode < CEIL_IROL_R {
            let dst = (instr.dst % 8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::IrolR;
            ibc.dst = dst;
            if src != dst {
                ibc.src = src;
            } else {
                ibc.src = 8;
                ibc.imm = instr.imm32 as u64;
            }
            register_usage[dst] = i as i32;
        } else if opcode < CEIL_ISWAP_R {
            let dst = (instr.dst % 8) as usize;
            let src = (instr.src % 8) as usize;
            if src != dst {
                ibc.itype = InstructionType::IswapR;
                ibc.dst = dst;
                ibc.src = src;
                register_usage[dst] = i as i32;
                register_usage[src] = i as i32;
            } else {
                ibc.itype = InstructionType::Nop;
            }
        } else if opcode < CEIL_FSWAP_R {
            let dst = (instr.dst % 8) as usize;
            ibc.itype = InstructionType::FswapR;
            if dst < REGISTER_COUNT_FLT {
                ibc.dst = dst;
                ibc.fswap_is_e = false;
            } else {
                ibc.dst = dst - REGISTER_COUNT_FLT;
                ibc.fswap_is_e = true;
            }
        } else if opcode < CEIL_FADD_R {
            let dst = (instr.dst % REGISTER_COUNT_FLT as u8) as usize;
            let src = (instr.src % REGISTER_COUNT_FLT as u8) as usize;
            ibc.itype = InstructionType::FaddR;
            ibc.dst = dst;
            ibc.src = src;
        } else if opcode < CEIL_FADD_M {
            let dst = (instr.dst % REGISTER_COUNT_FLT as u8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::FaddM;
            ibc.dst = dst;
            ibc.src = src;
            ibc.mem_mask = if instr.get_mod_mem() != 0 {
                SCRATCHPAD_L1_MASK
            } else {
                SCRATCHPAD_L2_MASK
            };
            ibc.imm = sign_extend_2s_compl(instr.imm32);
        } else if opcode < CEIL_FSUB_R {
            let dst = (instr.dst % REGISTER_COUNT_FLT as u8) as usize;
            let src = (instr.src % REGISTER_COUNT_FLT as u8) as usize;
            ibc.itype = InstructionType::FsubR;
            ibc.dst = dst;
            ibc.src = src;
        } else if opcode < CEIL_FSUB_M {
            let dst = (instr.dst % REGISTER_COUNT_FLT as u8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::FsubM;
            ibc.dst = dst;
            ibc.src = src;
            ibc.mem_mask = if instr.get_mod_mem() != 0 {
                SCRATCHPAD_L1_MASK
            } else {
                SCRATCHPAD_L2_MASK
            };
            ibc.imm = sign_extend_2s_compl(instr.imm32);
        } else if opcode < CEIL_FSCAL_R {
            let dst = (instr.dst % REGISTER_COUNT_FLT as u8) as usize;
            ibc.itype = InstructionType::FscalR;
            ibc.dst = dst;
        } else if opcode < CEIL_FMUL_R {
            let dst = (instr.dst % REGISTER_COUNT_FLT as u8) as usize;
            let src = (instr.src % REGISTER_COUNT_FLT as u8) as usize;
            ibc.itype = InstructionType::FmulR;
            ibc.dst = dst;
            ibc.src = src;
            ibc.dst_is_e = true; // FMUL_R targets e[] registers
        } else if opcode < CEIL_FDIV_M {
            let dst = (instr.dst % REGISTER_COUNT_FLT as u8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::FdivM;
            ibc.dst = dst;
            ibc.src = src;
            ibc.dst_is_e = true;
            ibc.mem_mask = if instr.get_mod_mem() != 0 {
                SCRATCHPAD_L1_MASK
            } else {
                SCRATCHPAD_L2_MASK
            };
            ibc.imm = sign_extend_2s_compl(instr.imm32);
        } else if opcode < CEIL_FSQRT_R {
            let dst = (instr.dst % REGISTER_COUNT_FLT as u8) as usize;
            ibc.itype = InstructionType::FsqrtR;
            ibc.dst = dst;
            ibc.dst_is_e = true;
        } else if opcode < CEIL_CBRANCH {
            let creg = (instr.dst % 8) as usize;
            ibc.itype = InstructionType::Cbranch;
            ibc.dst = creg;
            ibc.target = register_usage[creg] as i16;
            let shift = instr.get_mod_cond() + CONDITION_OFFSET;
            ibc.imm = sign_extend_2s_compl(instr.imm32) | (1u64 << shift);
            if CONDITION_OFFSET > 0 || shift > 0 {
                ibc.imm &= !(1u64 << (shift - 1));
            }
            ibc.mem_mask = CONDITION_MASK << shift;
            // Mark all registers as used
            for j in 0..REGISTERS_COUNT {
                register_usage[j] = i as i32;
            }
        } else if opcode < CEIL_CFROUND {
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::Cfround;
            ibc.src = src;
            ibc.imm = (instr.imm32 & 63) as u64;
        } else {
            // ISTORE (opcode < 256, CEIL_ISTORE wraps)
            let dst = (instr.dst % 8) as usize;
            let src = (instr.src % 8) as usize;
            ibc.itype = InstructionType::Istore;
            ibc.dst = dst;
            ibc.src = src;
            ibc.imm = sign_extend_2s_compl(instr.imm32);
            if instr.get_mod_cond() < STORE_L3_CONDITION {
                ibc.mem_mask = if instr.get_mod_mem() != 0 {
                    SCRATCHPAD_L1_MASK
                } else {
                    SCRATCHPAD_L2_MASK
                };
            } else {
                ibc.mem_mask = SCRATCHPAD_L3_MASK;
            }
        }

    }
}

// ============================================================================
// Bytecode execution
// ============================================================================

fn execute_bytecode(
    bytecode: &[BytecodeInstruction], // program_size entries (sliced by caller)
    nreg: &mut NativeRegisterFile,
    scratchpad: &mut [u8],
    config: &ProgramConfiguration,
    version: RxVersion,
) {
    let mut pc: i32 = 0;
    let len = bytecode.len() as i32;

    // Safety: all register indices (dst, src) are < 8 (masked to % 8 during compilation).
    // All scratchpad offsets are masked to be within SCRATCHPAD_L3_SIZE.
    // Bytecode indices are bounded by the program size: pc is only ever set to
    // 0..len via the while condition, and CBRANCH targets are generated < program_size.
    unsafe {
    while pc < len {
        let ibc = bytecode.get_unchecked(pc as usize);
        match ibc.itype {
            InstructionType::IaddRs => {
                let src_val = nreg.r(ibc.src);
                *nreg.r_mut(ibc.dst) = nreg.r(ibc.dst)
                    .wrapping_add((src_val << ibc.shift).wrapping_add(ibc.imm));
            }
            InstructionType::IaddM => {
                let src_val = if ibc.src < 8 { nreg.r(ibc.src) } else { 0 };
                let addr = (src_val.wrapping_add(ibc.imm) as u32 & ibc.mem_mask) as usize;
                *nreg.r_mut(ibc.dst) = nreg.r(ibc.dst).wrapping_add(load64(scratchpad, addr));
            }
            InstructionType::IsubR => {
                let src_val = if ibc.src < 8 { nreg.r(ibc.src) } else { ibc.imm };
                *nreg.r_mut(ibc.dst) = nreg.r(ibc.dst).wrapping_sub(src_val);
            }
            InstructionType::IsubM => {
                let src_val = if ibc.src < 8 { nreg.r(ibc.src) } else { 0 };
                let addr = (src_val.wrapping_add(ibc.imm) as u32 & ibc.mem_mask) as usize;
                *nreg.r_mut(ibc.dst) = nreg.r(ibc.dst).wrapping_sub(load64(scratchpad, addr));
            }
            InstructionType::ImulR => {
                let src_val = if ibc.src < 8 { nreg.r(ibc.src) } else { ibc.imm };
                *nreg.r_mut(ibc.dst) = nreg.r(ibc.dst).wrapping_mul(src_val);
            }
            InstructionType::ImulM => {
                let src_val = if ibc.src < 8 { nreg.r(ibc.src) } else { 0 };
                let addr = (src_val.wrapping_add(ibc.imm) as u32 & ibc.mem_mask) as usize;
                *nreg.r_mut(ibc.dst) = nreg.r(ibc.dst).wrapping_mul(load64(scratchpad, addr));
            }
            InstructionType::ImulhR => {
                *nreg.r_mut(ibc.dst) = mulh(nreg.r(ibc.dst), nreg.r(ibc.src));
            }
            InstructionType::ImulhM => {
                let src_val = if ibc.src < 8 { nreg.r(ibc.src) } else { 0 };
                let addr = (src_val.wrapping_add(ibc.imm) as u32 & ibc.mem_mask) as usize;
                *nreg.r_mut(ibc.dst) = mulh(nreg.r(ibc.dst), load64(scratchpad, addr));
            }
            InstructionType::IsmulhR => {
                *nreg.r_mut(ibc.dst) = smulh(nreg.r(ibc.dst) as i64, nreg.r(ibc.src) as i64);
            }
            InstructionType::IsmulhM => {
                let src_val = if ibc.src < 8 { nreg.r(ibc.src) } else { 0 };
                let addr = (src_val.wrapping_add(ibc.imm) as u32 & ibc.mem_mask) as usize;
                *nreg.r_mut(ibc.dst) = smulh(nreg.r(ibc.dst) as i64, load64(scratchpad, addr) as i64);
            }
            InstructionType::InegR => {
                *nreg.r_mut(ibc.dst) = (!nreg.r(ibc.dst)).wrapping_add(1);
            }
            InstructionType::IxorR => {
                let src_val = if ibc.src < 8 { nreg.r(ibc.src) } else { ibc.imm };
                *nreg.r_mut(ibc.dst) ^= src_val;
            }
            InstructionType::IxorM => {
                let src_val = if ibc.src < 8 { nreg.r(ibc.src) } else { 0 };
                let addr = (src_val.wrapping_add(ibc.imm) as u32 & ibc.mem_mask) as usize;
                *nreg.r_mut(ibc.dst) ^= load64(scratchpad, addr);
            }
            InstructionType::IrorR => {
                let src_val = if ibc.src < 8 { nreg.r(ibc.src) } else { ibc.imm };
                *nreg.r_mut(ibc.dst) = rotr64(nreg.r(ibc.dst), src_val);
            }
            InstructionType::IrolR => {
                let src_val = if ibc.src < 8 { nreg.r(ibc.src) } else { ibc.imm };
                *nreg.r_mut(ibc.dst) = rotl64(nreg.r(ibc.dst), src_val);
            }
            InstructionType::IswapR => {
                let tmp = nreg.r(ibc.dst);
                *nreg.r_mut(ibc.dst) = nreg.r(ibc.src);
                *nreg.r_mut(ibc.src) = tmp;
            }
            InstructionType::FswapR => {
                if ibc.fswap_is_e {
                    *nreg.e_mut(ibc.dst) = swap_f128(nreg.e(ibc.dst));
                } else {
                    *nreg.f_mut(ibc.dst) = swap_f128(nreg.f(ibc.dst));
                }
            }
            InstructionType::FaddR => {
                let (lo, hi) = nreg.f(ibc.dst);
                let (slo, shi) = nreg.a(ibc.src);
                *nreg.f_mut(ibc.dst) = (lo + slo, hi + shi);
            }
            InstructionType::FaddM => {
                let addr = (nreg.r(ibc.src).wrapping_add(ibc.imm) as u32 & ibc.mem_mask) as usize;
                let fsrc = cvt_packed_int_vec_f128(scratchpad, addr);
                let (lo, hi) = nreg.f(ibc.dst);
                *nreg.f_mut(ibc.dst) = (lo + fsrc.0, hi + fsrc.1);
            }
            InstructionType::FsubR => {
                let (lo, hi) = nreg.f(ibc.dst);
                let (slo, shi) = nreg.a(ibc.src);
                *nreg.f_mut(ibc.dst) = (lo - slo, hi - shi);
            }
            InstructionType::FsubM => {
                let addr = (nreg.r(ibc.src).wrapping_add(ibc.imm) as u32 & ibc.mem_mask) as usize;
                let fsrc = cvt_packed_int_vec_f128(scratchpad, addr);
                let (lo, hi) = nreg.f(ibc.dst);
                *nreg.f_mut(ibc.dst) = (lo - fsrc.0, hi - fsrc.1);
            }
            InstructionType::FscalR => {
                let mask = 0x80F0000000000000u64;
                let (lo, hi) = nreg.f(ibc.dst);
                *nreg.f_mut(ibc.dst) = (
                    f64::from_bits(f64::to_bits(lo) ^ mask),
                    f64::from_bits(f64::to_bits(hi) ^ mask),
                );
            }
            InstructionType::FmulR => {
                let (lo, hi) = nreg.e(ibc.dst);
                let (slo, shi) = nreg.a(ibc.src);
                *nreg.e_mut(ibc.dst) = (lo * slo, hi * shi);
            }
            InstructionType::FdivM => {
                let addr = (nreg.r(ibc.src).wrapping_add(ibc.imm) as u32 & ibc.mem_mask) as usize;
                let fsrc = mask_register_exponent_mantissa(
                    config,
                    cvt_packed_int_vec_f128(scratchpad, addr),
                );
                let (lo, hi) = nreg.e(ibc.dst);
                *nreg.e_mut(ibc.dst) = (lo / fsrc.0, hi / fsrc.1);
            }
            InstructionType::FsqrtR => {
                let (lo, hi) = nreg.e(ibc.dst);
                *nreg.e_mut(ibc.dst) = (lo.sqrt(), hi.sqrt());
            }
            InstructionType::Cbranch => {
                *nreg.r_mut(ibc.dst) = nreg.r(ibc.dst).wrapping_add(ibc.imm);
                if (nreg.r(ibc.dst) & ibc.mem_mask as u64) == 0 {
                    pc = ibc.target as i32;
                }
            }
            InstructionType::Cfround => {
                // V2: conditional — the mode is written only when bits 2-5 of
                // the rotated source are all zero (1/16 chance). Spec §5.4.1.
                let rotated = nreg.r(ibc.src).rotate_right(ibc.imm as u32);
                if version == RxVersion::V1 || (rotated & 60) == 0 {
                    set_rounding_mode((rotated & 3) as u32);
                }
            }
            InstructionType::Istore => {
                let addr = (nreg.r(ibc.dst).wrapping_add(ibc.imm) as u32 & ibc.mem_mask) as usize;
                store64(scratchpad, addr, nreg.r(ibc.src));
            }
            InstructionType::Nop => {}
        }

        pc += 1;
    }
    } // unsafe
}

// ============================================================================
// VM execution for one program chain
// ============================================================================

#[cfg(target_arch = "aarch64")]
#[allow(clippy::too_many_arguments)]
fn execute_vm(
    nreg: &mut NativeRegisterFile,
    scratchpad: &mut [u8],
    program_bytes: &[u8],
    cache_memory: &[u8],
    ss_programs: &[SuperscalarProgram; 8],
    dataset: Option<&RandomXDataset>,
    bytecode_buf: &mut [BytecodeInstruction; RANDOMX_PROGRAM_SIZE_MAX],
    jit: Option<&mut super::jit::JitCompiler>,
    version: RxVersion,
    iterations: usize,
    use_native_loop: bool,
) -> LoopState {
    execute_vm_inner(nreg, scratchpad, program_bytes, cache_memory, ss_programs, dataset, bytecode_buf, jit, version, iterations, use_native_loop)
}

#[cfg(not(target_arch = "aarch64"))]
#[allow(clippy::too_many_arguments)]
fn execute_vm(
    nreg: &mut NativeRegisterFile,
    scratchpad: &mut [u8],
    program_bytes: &[u8],
    cache_memory: &[u8],
    ss_programs: &[SuperscalarProgram; 8],
    dataset: Option<&RandomXDataset>,
    bytecode_buf: &mut [BytecodeInstruction; RANDOMX_PROGRAM_SIZE_MAX],
    version: RxVersion,
    iterations: usize,
    _use_native_loop: bool,
) -> LoopState {
    execute_vm_inner(nreg, scratchpad, program_bytes, cache_memory, ss_programs, dataset, bytecode_buf, version, iterations)
}


/// Derive the per-program parameters that the entropy block encodes.
///
/// Extracted so the native-loop JIT and the interpreter provably agree on them
/// — the JIT bakes these in at compile time, so a divergent derivation would be
/// invisible until hashes came out wrong.
pub(crate) fn derive_program_params(
    program_bytes: &[u8],
) -> (ProgramConfiguration, u32, u32, u64) {
    let entropy = |idx: usize| -> u64 {
        let off = ENTROPY_OFFSET + idx * 8;
        u64::from_le_bytes(program_bytes[off..off + 8].try_into().unwrap())
    };

    let ma = (entropy(8) as u32) & CACHE_LINE_ALIGN_MASK;
    let mx = entropy(10) as u32;

    let address_registers = entropy(12);
    let config = ProgramConfiguration {
        e_mask: [get_float_mask(entropy(14)), get_float_mask(entropy(15))],
        read_reg0: (address_registers & 1) as usize,
        read_reg1: 2 + ((address_registers >> 1) & 1) as usize,
        read_reg2: 4 + ((address_registers >> 2) & 1) as usize,
        read_reg3: 6 + ((address_registers >> 3) & 1) as usize,
    };

    let dataset_offset = (entropy(13) % (DATASET_EXTRA_ITEMS + 1)) * CACHE_LINE_SIZE as u64;

    (config, ma, mx, dataset_offset)
}

/// The complete set of preconditions the native-loop guard in
/// `execute_vm_inner` checks. Single definition on purpose: `RandomXVm::
/// native_loop_effective` reports through this same function, so what the miner
/// *says* it is running and what it *runs* cannot drift (issue #4).
#[cfg(target_arch = "aarch64")]
fn native_loop_applies(
    use_native_loop: bool,
    version: RxVersion,
    has_dataset: bool,
    has_jit: bool,
) -> bool {
    use_native_loop && version == RxVersion::V1 && has_dataset && has_jit
}

#[allow(clippy::too_many_arguments)]
fn execute_vm_inner(
    nreg: &mut NativeRegisterFile,
    scratchpad: &mut [u8],
    program_bytes: &[u8],
    cache_memory: &[u8],
    ss_programs: &[SuperscalarProgram; 8],
    dataset: Option<&RandomXDataset>,
    bytecode_buf: &mut [BytecodeInstruction; RANDOMX_PROGRAM_SIZE_MAX],
    #[cfg(target_arch = "aarch64")] mut jit: Option<&mut super::jit::JitCompiler>,
    version: RxVersion,
    iterations: usize,
    // Opt in to the self-driving native loop (DESIGN_JIT_NATIVE_LOOP.md stage
    // C). Ignored unless every precondition the emitted code assumes holds:
    // v1, full mode, aarch64 JIT present.
    #[cfg(target_arch = "aarch64")] use_native_loop: bool,
) -> LoopState {
    // NOTE: Rounding mode is NOT reset per-chain. C++ resets once before all chains,
    // and lets CFROUND changes carry over between chains. Caller must call set_rounding_mode(0)
    // once before the chain loop.

    // C++ creates a fresh NativeRegisterFile per execute() call.
    // Reset r-registers to zero; f/e are overwritten each iteration; a is set below.
    nreg.r = [0u64; REGISTERS_COUNT];

    // Initialize from entropy (at the start of program layout)
    let entropy = |idx: usize| -> u64 {
        let off = ENTROPY_OFFSET + idx * 8;
        u64::from_le_bytes(
            program_bytes[off..off + 8]
                .try_into()
                .unwrap(),
        )
    };

    // Initialize a-registers from entropy[0..7]
    for i in 0..REGISTER_COUNT_FLT {
        nreg.a[i] = (
            f64::from_bits(get_small_positive_float_bits(entropy(i * 2))),
            f64::from_bits(get_small_positive_float_bits(entropy(i * 2 + 1))),
        );
    }

    let (config, ma, mx, dataset_offset) = derive_program_params(program_bytes);

    // Compile program into pre-allocated buffer
    let program_size = version.program_size();
    let mut register_usage = [0i32; REGISTERS_COUNT];
    compile_program(program_bytes, &mut register_usage, bytecode_buf, program_size);
    let bytecode = &bytecode_buf[..program_size];

    // Native loop: the emitted code drives all `iterations` itself, keeping the
    // register file in ARM64 registers across iterations instead of spilling it
    // to `nreg` and reloading 2048 times. Only valid for v1 + full mode — the
    // emitted iteration tail hard-codes v1's `f ^= e` and mx-aliasing and reads
    // the dataset with no light-mode fallback, so anything else falls through
    // to the per-iteration body JIT below. `compile_native_loop` asserts the
    // version too, so a miswired caller trips there rather than mining garbage.
    //
    // The `let` half re-tests `dataset`/`jit` only because the bindings are
    // needed below; `native_loop_applies` has already decided. If a fifth
    // precondition is ever added it MUST go in `native_loop_applies`, not here,
    // or `RandomXVm::native_loop_effective` — and therefore the startup report
    // and the share verifier — will start lying again (issue #4).
    #[cfg(target_arch = "aarch64")]
    if native_loop_applies(use_native_loop, version, dataset.is_some(), jit.is_some())
        && let (Some(ds), Some(jit)) = (dataset, jit.as_mut())
    {
        jit.compile_native_loop(bytecode, version, &config, ma, mx, dataset_offset);
        let f = unsafe { jit.get_loop_fn() };
        // Must be a real 32-byte buffer: the epilogue stores ma/mx/sp_addr0/
        // sp_addr1 through this pointer unconditionally.
        let mut out = [0u64; 4];
        unsafe {
            f(
                nreg as *mut NativeRegisterFile,
                scratchpad.as_mut_ptr(),
                ds.as_ptr(),
                iterations as u64,
                out.as_mut_ptr(),
            );
        }
        return LoopState {
            ma: out[0] as u32,
            mx: out[1] as u32,
            sp_addr0: out[2] as u32,
            sp_addr1: out[3] as u32,
        };
    }

    // JIT compile the bytecode to native code (aarch64 only)
    #[cfg(target_arch = "aarch64")]
    let jit_fn = jit.as_mut().map(|jit| {
        jit.compile(bytecode, version);
        unsafe { jit.get_fn() }
    });

    let mut sp_addr0 = mx;
    let mut sp_addr1 = ma;
    let mut mem_mx = mx;
    let mut mem_ma = ma;

    // Main execution loop — all register accesses are unchecked since indices
    // are always valid (read_reg0..3 are 0-7, loop i is 0-7 or 0-3).
    for _ic in 0..iterations {
        unsafe {
        let sp_mix = nreg.r(config.read_reg0) ^ nreg.r(config.read_reg1);
        sp_addr0 ^= sp_mix as u32;
        sp_addr0 &= SCRATCHPAD_L3_MASK64;
        sp_addr1 ^= (sp_mix >> 32) as u32;
        sp_addr1 &= SCRATCHPAD_L3_MASK64;

        // Load r-registers from scratchpad
        for i in 0..REGISTERS_COUNT {
            *nreg.r_mut(i) ^= load64(scratchpad, sp_addr0 as usize + 8 * i);
        }

        // Load f-registers (convert int pairs to float)
        for i in 0..REGISTER_COUNT_FLT {
            *nreg.f_mut(i) = cvt_packed_int_vec_f128(scratchpad, sp_addr1 as usize + 8 * i);
        }

        // Load e-registers (convert int pairs to float, then mask)
        for i in 0..REGISTER_COUNT_FLT {
            *nreg.e_mut(i) = mask_register_exponent_mantissa(
                &config,
                cvt_packed_int_vec_f128(
                    scratchpad,
                    sp_addr1 as usize + 8 * (REGISTER_COUNT_FLT + i),
                ),
            );
        }
        } // unsafe

        // Execute bytecode — JIT on aarch64, interpreter fallback elsewhere
        #[cfg(target_arch = "aarch64")]
        {
            if let Some(f) = jit_fn {
                // JIT: call native code. It reads/writes nreg directly.
                unsafe { f(nreg as *mut NativeRegisterFile, scratchpad.as_mut_ptr(), &config as *const ProgramConfiguration) };
            } else {
                execute_bytecode(bytecode, nreg, scratchpad, &config, version);
            }
        }
        #[cfg(not(target_arch = "aarch64"))]
        execute_bytecode(bytecode, nreg, scratchpad, &config, version);

        // Dataset read
        let read_ptr = dataset_offset + (mem_ma as u64 & CACHE_LINE_ALIGN_MASK as u64);

        unsafe {
        // spMix2 goes into `mp`: mx for V1, ma for V2 (prefetch then runs two
        // iterations ahead of the read). RANDOMX_V2_SEMANTICS.md §4. The read
        // address (`read_ptr`) was captured from the pre-XOR `ma` above.
        let sp_mix2 = (nreg.r(config.read_reg2) ^ nreg.r(config.read_reg3)) as u32;
        match version {
            RxVersion::V1 => mem_mx ^= sp_mix2,
            RxVersion::V2 => mem_ma ^= sp_mix2,
        }

        // Full mode: array lookup. Light mode: compute on-the-fly.
        //
        // This split is load-bearing beyond performance, and the dependency is
        // not local. `cache_memory` and `ss_programs` are the only route by
        // which the cache key influences a hash, and this is their only read
        // during hashing — which is why `RandomXVm::new_full` builds no Argon2d
        // cache at all, and why the share verifier is documented as keyed to
        // the *dataset* rather than the seed. A lazily-filled dataset with a
        // compute-on-miss path here would make the key load-bearing again and
        // silently weaken `share_verifier_builds_lazily_and_resets_on_seed_rotation`,
        // which leans on the dataset being the only staleness vector.
        // See `ShareVerifier::rekey` (review round 11, R11-F3).
        let item_number = read_ptr / CACHE_LINE_SIZE as u64;
        let dataset_line = match dataset {
            Some(ds) => *ds.get_item(item_number),
            None => init_dataset_item(cache_memory, ss_programs, item_number),
        };
        for i in 0..REGISTERS_COUNT {
            *nreg.r_mut(i) ^= *dataset_line.get_unchecked(i);
        }

        // Swap mx and ma
        std::mem::swap(&mut mem_mx, &mut mem_ma);

        // Prefetch the just-XORed `mp` value (post-swap: mem_ma for V1 — read
        // next iteration; mem_mx for V2 — read the iteration after that).
        // Issued early so the hardware has the full remainder of the iteration to fetch.
        #[cfg(target_arch = "aarch64")]
        if let Some(ds) = dataset {
            let mp = match version {
                RxVersion::V1 => mem_ma,
                RxVersion::V2 => mem_mx,
            };
            let next_read_ptr = dataset_offset + (mp as u64 & CACHE_LINE_ALIGN_MASK as u64);
            let addr = ds.as_ptr().add(next_read_ptr as usize);
            std::arch::asm!("prfm pldl1keep, [{addr}]", addr = in(reg) addr, options(nostack, readonly, preserves_flags));
        }

        // Store r-registers back to scratchpad
        for i in 0..REGISTERS_COUNT {
            store64(scratchpad, sp_addr1 as usize + 8 * i, nreg.r(i));
        }

        // Combine f with e: V1 XORs; V2 runs 4 single AES rounds per f-register
        // with the live e-registers as round keys (RANDOMX_V2_SEMANTICS.md §3).
        match version {
            RxVersion::V1 => {
                for i in 0..REGISTER_COUNT_FLT {
                    *nreg.f_mut(i) = xor_f128(nreg.f(i), nreg.e(i));
                }
            }
            RxVersion::V2 => aes_mix_f_e(nreg),
        }

        // Store f-registers back to scratchpad
        for i in 0..REGISTER_COUNT_FLT {
            store_f128(scratchpad, sp_addr0 as usize + 16 * i, nreg.f(i));
        }

        // Prefetch the next iteration's scratchpad regions.
        // sp_addr0/sp_addr1 reset to 0, so the next values are simply
        // (sp_mix as u32) & MASK and ((sp_mix >> 32) as u32) & MASK
        // where sp_mix uses r-registers AFTER the dataset XOR above.
        //
        // Two lines, not four: each iteration touches exactly 64 bytes at
        // sp_addr0 (r loads / f stores) and 64 at sp_addr1 (f+e loads / r
        // stores), and SCRATCHPAD_L3_MASK64 makes both 64-byte aligned. Apple
        // Silicon cache lines are 128 bytes (`hw.cachelinesize`), so each of
        // those regions lies wholly within a single line. The `+64` prefetches
        // this code used to issue therefore either re-fetched the same line or
        // pulled an adjacent line that is never read — 32,768 wasted prefetches
        // per hash plus the L1 pollution that comes with them.
        #[cfg(target_arch = "aarch64")]
        {
            let next_sp_mix = nreg.r(config.read_reg0) ^ nreg.r(config.read_reg1);
            let next_sp_addr0 = (next_sp_mix as u32 & SCRATCHPAD_L3_MASK64) as usize;
            let next_sp_addr1 = ((next_sp_mix >> 32) as u32 & SCRATCHPAD_L3_MASK64) as usize;
            let base = scratchpad.as_ptr();
            let a0 = base.add(next_sp_addr0);
            let a2 = base.add(next_sp_addr1);
            std::arch::asm!(
                "prfm pldl1keep, [{a0}]",
                "prfm pldl1keep, [{a2}]",
                a0 = in(reg) a0, a2 = in(reg) a2,
                options(nostack, readonly, preserves_flags),
            );
        }

        sp_addr0 = 0;
        sp_addr1 = 0;
        } // unsafe
    }

    LoopState { ma: mem_ma, mx: mem_mx, sp_addr0, sp_addr1 }
}


// ---------------------------------------------------------------------------
// Test-only hooks for the native-loop differential test
// (DESIGN_JIT_NATIVE_LOOP.md stage B). These exist so the test exercises the
// real interpreter loop rather than a re-implementation of it, which could
// share the very bug under test.
// ---------------------------------------------------------------------------

/// Reset the FP rounding mode, mirroring `calculate_hash`'s
/// `set_rounding_mode(0)` at the start of a hash. Both paths in the
/// differential test must start from the same mode: CFROUND writes FPCR and
/// deliberately never restores it (the mode carries across program chains), so
/// running one path leaves the mode altered for the next.
#[cfg(all(test, target_arch = "aarch64"))]
pub(crate) fn reset_rounding_mode_for_test() {
    set_rounding_mode(0);
}

/// Scratchpad size, so tests size their buffers from the same constant the JIT
/// masks against rather than a local copy that could drift.
#[cfg(all(test, target_arch = "aarch64"))]
pub(crate) fn scratchpad_size() -> usize {
    SCRATCHPAD_L3_SIZE
}

/// Read the current FP rounding mode, so the differential test can confirm
/// both paths leave it in the same state (design C3).
#[cfg(all(test, target_arch = "aarch64"))]
pub(crate) fn read_rounding_mode_for_test() -> u64 {
    // save_rounding_mode returns u32 on x86_64 and u64 on aarch64; widen.
    #[allow(clippy::useless_conversion)]
    {
        save_rounding_mode() as u64
    }
}

/// Seed the loop's live inputs exactly as `execute_vm_inner` does: r zeroed,
/// a-registers from the program entropy. The native-loop prologue reads both
/// from `nreg`, so the JIT path must start from the same state.
#[cfg(all(test, target_arch = "aarch64"))]
pub(crate) fn init_registers_from_entropy_for_test(
    nreg: &mut NativeRegisterFile,
    program_bytes: &[u8],
) {
    let entropy = |idx: usize| -> u64 {
        let off = ENTROPY_OFFSET + idx * 8;
        u64::from_le_bytes(program_bytes[off..off + 8].try_into().unwrap())
    };
    nreg.r = [0u64; REGISTERS_COUNT];
    for i in 0..REGISTER_COUNT_FLT {
        nreg.a[i] = (
            f64::from_bits(get_small_positive_float_bits(entropy(i * 2))),
            f64::from_bits(get_small_positive_float_bits(entropy(i * 2 + 1))),
        );
    }
}

/// Run the real interpreter/body-JIT loop for `iterations` and return its
/// loop-carried state.
#[cfg(all(test, target_arch = "aarch64"))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_vm_for_test(
    nreg: &mut NativeRegisterFile,
    scratchpad: &mut [u8],
    program_bytes: &[u8],
    dataset: Option<&std::sync::Arc<RandomXDataset>>,
    bytecode_buf: &mut [BytecodeInstruction; RANDOMX_PROGRAM_SIZE_MAX],
    jit: Option<&mut super::jit::JitCompiler>,
    version: RxVersion,
    iterations: usize,
) -> LoopState {
    // Unused when `dataset` is Some (they only feed light mode's
    // init_dataset_item), but the signature requires them.
    let cache: Vec<u8> = Vec::new();
    let mut ss_gen = Blake2Generator::new(b"diff-test", 0);
    let dummy_programs: [SuperscalarProgram; 8] =
        std::array::from_fn(|_| generate_superscalar(&mut ss_gen));
    execute_vm(
        nreg,
        scratchpad,
        program_bytes,
        &cache,
        &dummy_programs,
        dataset.map(|d| d.as_ref()),
        bytecode_buf,
        jit,
        version,
        iterations,
        // The differential test drives the native loop itself, via
        // `compile_native_loop`; this hook is the interpreter/body-JIT side of
        // the comparison and must never take the native path.
        false,
    )
}

// ============================================================================
// Public API
// ============================================================================

/// RandomX commitment: `blake2b_256(input ‖ hash)` (tevador/RandomX#265).
///
/// For rx/2 (Monero HF v17) the commitment — not the raw RandomX hash — is the
/// value compared against the mining target and submitted as the Stratum
/// `result`; the raw hash travels in the new `commitment` field. `input` must
/// be the exact nonced hashing blob that produced `hash`, byte-for-byte.
/// See RANDOMX_V2_SEMANTICS.md §5.
pub fn calculate_commitment(input: &[u8], hash: &[u8; 32]) -> [u8; 32] {
    let mut buf = Vec::with_capacity(input.len() + 32);
    buf.extend_from_slice(input);
    buf.extend_from_slice(hash);
    blake2b_256(&buf)
}

/// Calculate a RandomX hash (light mode, V1).
/// `key` is the cache key (seed_hash from pool).
/// `input` is the data to hash (block header blob).
/// Returns 32-byte hash.
pub fn calculate_hash(key: &[u8], input: &[u8]) -> [u8; 32] {
    calculate_hash_versioned(key, input, RxVersion::V1)
}

/// Calculate a RandomX v2 (rx/2) hash (light mode).
pub fn calculate_hash_v2(key: &[u8], input: &[u8]) -> [u8; 32] {
    calculate_hash_versioned(key, input, RxVersion::V2)
}

fn calculate_hash_versioned(key: &[u8], input: &[u8], version: RxVersion) -> [u8; 32] {
    // Save and restore FP rounding mode around the entire hash
    let saved_rm = save_rounding_mode();

    // Step 1: Initialize cache from key using Argon2d
    let cache_memory = argon2d_cache(key);

    // Step 2: Generate 8 SuperscalarHash programs from key
    let mut generator = Blake2Generator::new(key, 0);
    let ss_programs: [SuperscalarProgram; 8] = std::array::from_fn(|_| {
        generate_superscalar(&mut generator)
    });

    // Step 3: Blake2b-512(input) -> tempHash (64 bytes)
    let mut temp_hash = blake2b_512(input);

    // Step 4: Fill scratchpad with fillAes1Rx4(tempHash)
    // Note: fillAes1Rx4 modifies temp_hash (AES state carried through)
    let mut scratchpad = vec![0u8; SCRATCHPAD_L3_SIZE];
    fill_aes_1rx4(
        <&mut [u8; 64]>::try_from(&mut temp_hash[..]).unwrap(),
        &mut scratchpad,
    );


    // Initialize native register file
    let mut nreg = NativeRegisterFile::new();

    // Reset rounding mode once before all chains (matches C++ resetRoundingMode)
    // CFROUND changes carry over between chains — do NOT reset per-chain.
    set_rounding_mode(0);

    // Step 5: Execute program chains
    let mut bytecode_buf: Box<[BytecodeInstruction; RANDOMX_PROGRAM_SIZE_MAX]> =
        Box::new(std::array::from_fn(|_| BytecodeInstruction::new()));
    let mut program_bytes = vec![0u8; version.program_bytes_size()];
    for chain in 0..RANDOMX_PROGRAM_COUNT {
        // Generate program from tempHash using fillAes4Rx4
        fill_aes_4rx4(
            <&[u8; 64]>::try_from(&temp_hash[..]).unwrap(),
            &mut program_bytes,
        );

        // Execute VM (light mode)
        execute_vm(
            &mut nreg,
            &mut scratchpad,
            &program_bytes,
            &cache_memory,
            &ss_programs,
            None,
            &mut bytecode_buf,
            #[cfg(target_arch = "aarch64")]
            None,
            version,
            RANDOMX_PROGRAM_ITERATIONS,
            false, // light mode: no dataset for the native loop to read
        );

        if chain < RANDOMX_PROGRAM_COUNT - 1 {
            // Serialize register file and compute Blake2b-512 for next tempHash
            let reg_bytes = serialize_register_file(&nreg);

            temp_hash = blake2b_512(&reg_bytes);
        }
    }

    // Step 6: Final result
    // hashAes1Rx4(scratchpad) -> overwrite a-registers
    let aes_hash = hash_aes_1rx4(&scratchpad);
    // Write AES hash into the a-registers portion of nreg
    for i in 0..REGISTER_COUNT_FLT {
        let off = i * 16;
        nreg.a[i] = (
            f64::from_bits(u64::from_le_bytes(
                aes_hash[off..off + 8].try_into().unwrap(),
            )),
            f64::from_bits(u64::from_le_bytes(
                aes_hash[off + 8..off + 16].try_into().unwrap(),
            )),
        );
    }

    // Blake2b(registerFile, 256) -> 32-byte output
    let reg_bytes = serialize_register_file(&nreg);
    let result: [u8; 32] = blake2b(32, &reg_bytes).try_into().unwrap();

    restore_rounding_mode(saved_rm);
    result
}

// ============================================================================
// Cached VM for mining (avoids recomputing Argon2d cache per hash)
// ============================================================================

/// A RandomX VM that caches the Argon2d cache and SuperscalarHash programs
/// across multiple hash calculations with the same key.
/// Supports both light mode (no dataset) and full mode (precomputed 2 GiB dataset).
pub struct RandomXVm {
    cache_memory: Vec<u8>,
    ss_programs: [SuperscalarProgram; 8],
    dataset: Option<Arc<RandomXDataset>>,
    scratchpad: Vec<u8>,
    program_bytes: Vec<u8>,
    bytecode: Box<[BytecodeInstruction; RANDOMX_PROGRAM_SIZE_MAX]>,
    version: RxVersion,
    nreg: NativeRegisterFile,
    pipeline_state: [u8; 64],
    #[cfg(target_arch = "aarch64")]
    jit: Option<super::jit::JitCompiler>,
    /// Whether to use the self-driving native loop. **On by default** as of
    /// stage D: **+6.8% to +7.4%** at 11 threads across two independent runs
    /// (96 of 96 paired rounds positive). The per-run CIs are much tighter than
    /// that spread and do NOT describe run-to-run reproducibility — see
    /// AUDIT.md 2026-09-02. Only takes effect on aarch64 +
    /// rx/0 + full mode; `set_native_loop(false)` forces the per-iteration body
    /// JIT back on. See DESIGN_JIT_NATIVE_LOOP.md and AUDIT.md 2026-09-01.
    use_native_loop: bool,
}

/// Build the per-VM JIT, reporting failure instead of swallowing it.
///
/// `JitCompiler::new()` fails when the `mmap(MAP_JIT)` region cannot be
/// allocated. That used to be `.ok()` with no log, and the consequence was not
/// just a quiet performance cliff: the mining VM fell back to the interpreter
/// while the startup line still announced the native loop, and the share
/// verifier — whose reference path *is* the interpreter — then compared the
/// interpreter against itself and reported a clean counter forever (issue #4,
/// review round 13, R13-F2). A safety net that cannot go red is worse than no
/// safety net, so this is loud.
///
/// It is deliberately not fatal: a VM without a JIT still mines correct hashes,
/// just slowly. `RandomXVm::native_loop_effective` is what makes the fallback
/// visible to everything downstream.
///
/// It runs for **every** `RandomXVm`, including `ShareVerifier::reference`'s
/// own VM, and the two cases differ — which is why the message names both. A
/// failure on the verifier's VM leaves verification correctly armed, but it
/// silently changes what the reference path *is*: interpreter instead of the
/// per-iteration body JIT. Nothing in the arming decision models that. It is
/// harmless only because `native_loop_diff_tests`, `test_native_loop_known_answer*`
/// and `test_vm_calculate_hash_jit` pin all three paths bit-identical.
#[cfg(target_arch = "aarch64")]
fn new_jit() -> Option<super::jit::JitCompiler> {
    match super::jit::JitCompiler::new() {
        Ok(jit) => Some(jit),
        Err(e) => {
            log::error!(
                "JIT allocation failed ({e}) — this VM falls back to the interpreter. \
                 What that costs depends on which VM this is. A worker's mining VM: \
                 hashrate far below normal, and share verification for that worker is \
                 switched off, because its mining path is now the interpreter and would \
                 otherwise be compared against itself. The share verifier's own \
                 reference VM: verification stays armed and still works, but the \
                 reference path silently becomes the interpreter instead of the \
                 per-iteration body JIT. Either way the hashes stay correct."
            );
            None
        }
    }
}

impl RandomXVm {
    /// Create a new VM in light mode (256 MiB cache, computes dataset items on-the-fly).
    pub fn new(key: &[u8]) -> Self {
        Self::new_versioned(key, RxVersion::V1)
    }

    /// Light-mode VM for a specific RandomX version.
    pub fn new_versioned(key: &[u8], version: RxVersion) -> Self {
        let cache_memory = argon2d_cache(key);
        let mut generator = Blake2Generator::new(key, 0);
        let ss_programs = std::array::from_fn(|_| generate_superscalar(&mut generator));
        RandomXVm {
            cache_memory,
            ss_programs,
            dataset: None,
            scratchpad: vec![0u8; SCRATCHPAD_L3_SIZE],
            program_bytes: vec![0u8; version.program_bytes_size()],
            bytecode: Box::new(std::array::from_fn(|_| BytecodeInstruction::new())),
            nreg: NativeRegisterFile::new(),
            pipeline_state: [0u8; 64],
            version,
            #[cfg(target_arch = "aarch64")]
            jit: new_jit(),
            use_native_loop: true,
        }
    }

    /// Create a new VM in full mode with a precomputed dataset.
    pub fn new_full(key: &[u8], dataset: Arc<RandomXDataset>) -> Self {
        Self::new_full_versioned(key, dataset, RxVersion::V1)
    }

    /// Full-mode VM for a specific RandomX version. Dataset contents are
    /// version-independent (same seed -> same dataset for rx/0 and rx/2).
    pub fn new_full_versioned(key: &[u8], dataset: Arc<RandomXDataset>, version: RxVersion) -> Self {
        // No Argon2d cache in full mode. `cache_memory` is read in exactly one
        // place — `init_dataset_item` on the `dataset == None` arm — so a VM
        // that owns a dataset never touches it. Building it anyway cost 256 MiB
        // and ~0.4 s *per VM*: at 11 workers that is 2.75 GiB resident and
        // never read. `reinit` still builds one if the VM is switched to light
        // mode. Found by MR !1 review round 7 (R7-F1).
        let cache_memory = Vec::new();
        let mut generator = Blake2Generator::new(key, 0);
        let ss_programs = std::array::from_fn(|_| generate_superscalar(&mut generator));
        RandomXVm {
            cache_memory,
            ss_programs,
            dataset: Some(dataset),
            scratchpad: vec![0u8; SCRATCHPAD_L3_SIZE],
            program_bytes: vec![0u8; version.program_bytes_size()],
            bytecode: Box::new(std::array::from_fn(|_| BytecodeInstruction::new())),
            nreg: NativeRegisterFile::new(),
            pipeline_state: [0u8; 64],
            version,
            #[cfg(target_arch = "aarch64")]
            jit: new_jit(),
            use_native_loop: true,
        }
    }

    /// Reinitialize for a new key. Pass `Some(dataset)` for full mode, `None` for light mode.
    pub fn reinit(&mut self, key: &[u8], dataset: Option<Arc<RandomXDataset>>) {
        // Only light mode reads the cache; see `new_full_versioned`. Dropping
        // any existing one keeps a VM that was light and is now full from
        // holding 256 MiB it will never read again.
        self.cache_memory = match dataset {
            Some(_) => Vec::new(),
            None => argon2d_cache(key),
        };
        let mut generator = Blake2Generator::new(key, 0);
        self.ss_programs = std::array::from_fn(|_| generate_superscalar(&mut generator));
        self.dataset = dataset;
    }

    /// Whether this VM would use the native loop. Test-only, and it exists for
    /// one specific reason: the share verifier's whole premise is that its VM is
    /// on the *reference* path, and no test could detect that premise breaking.
    /// Both paths produce identical hashes, so a comparison against a reference
    /// VM still passes if the verifier silently switched to the native loop —
    /// at which point verification compares the native loop against itself and
    /// reports a clean counter forever. That is structurally the same defect as
    /// the A/B benchmark measuring one arm against itself (review round 5, F1).
    #[cfg(test)]
    pub(crate) fn uses_native_loop(&self) -> bool {
        self.use_native_loop
    }

    /// Whether this VM will *actually* run the native loop — every
    /// precondition of `execute_vm_inner`'s guard, evaluated against this VM's
    /// own fields rather than modelled from the command line.
    ///
    /// This exists because the startup line used to model exactly one of those
    /// four terms (`--native-loop` on aarch64) and silently mispredicted the
    /// other three. The one that bit was `jit.is_some()`: a failed
    /// `mmap(MAP_JIT)` dropped the VM to the interpreter while the miner still
    /// announced the native loop, which in turn made share verification compare
    /// the interpreter against itself and report zero failures forever (issue
    /// #4, R13-F2).
    ///
    /// Callers should treat this as the authority for both reporting and for
    /// arming the share verifier. It is `false` on every non-aarch64 target,
    /// where there is no native loop at all.
    #[cfg(target_arch = "aarch64")]
    pub fn native_loop_effective(&self) -> bool {
        native_loop_applies(
            self.use_native_loop,
            self.version,
            self.dataset.is_some(),
            self.jit.is_some(),
        )
    }

    /// Always `false`: the native loop is emitted only for aarch64. Having the
    /// method exist on every target is what keeps the caller from re-deriving
    /// the target test with its own `cfg!` — which is how the verifier ended up
    /// armed on x86_64 against a mining path that was already the interpreter
    /// (issue #3, R13-F1).
    #[cfg(not(target_arch = "aarch64"))]
    pub fn native_loop_effective(&self) -> bool {
        false
    }

    /// Enable or disable the native-loop JIT path.
    ///
    /// Takes effect only where every precondition the emitted code assumes
    /// holds: aarch64, rx/0, full mode. Elsewhere it is silently ignored and
    /// execution stays on the per-iteration body JIT / interpreter.
    pub fn set_native_loop(&mut self, enabled: bool) {
        self.use_native_loop = enabled;
    }

    /// Select how the native loop reads the dataset (PERF-04, #70). `true`,
    /// the default since PERF-04, is four `LDNP` pairs + `PLDL1STRM`; `false`
    /// selects the original eight `LDR`s + `PLDL1KEEP`, kept for the
    /// `nativeloop_ab --arms nt` comparison. Both hash identically.
    ///
    /// Takes effect at the next hash without rebuilding the VM: the JIT blob
    /// is re-emitted from scratch for every program, so no blob compiled with
    /// the other style outlives the call. Ignored wherever the native loop is
    /// not used (see `set_native_loop`), including on every non-aarch64 target
    /// and on a VM whose JIT allocation failed.
    pub fn set_dataset_nt(&mut self, nt: bool) {
        #[cfg(target_arch = "aarch64")]
        if let Some(jit) = self.jit.as_mut() {
            jit.set_dataset_nt(nt);
        }
        #[cfg(not(target_arch = "aarch64"))]
        let _ = nt;
    }

    /// The dataset-read style the next native-loop compile will use (see
    /// `set_dataset_nt`): `true` unless `set_dataset_nt(false)` was called.
    /// `false` without a JIT and on non-aarch64 targets.
    /// Lets a benchmark confirm which arm got which style, which a checksum
    /// cannot: both styles hash identically.
    pub fn dataset_nt(&self) -> bool {
        #[cfg(target_arch = "aarch64")]
        return self.jit.as_ref().is_some_and(|j| j.dataset_nt());
        #[cfg(not(target_arch = "aarch64"))]
        false
    }

    /// The JIT's most recently emitted words, or `None` without a JIT.
    #[cfg(all(test, target_arch = "aarch64"))]
    pub(crate) fn jit_emitted_words(&self) -> Option<&[u32]> {
        self.jit.as_ref().map(|j| j.emitted_words())
    }

    /// Get references to the Argon2d cache and the SuperscalarHash programs.
    ///
    /// **The cache is empty for a full-mode VM.** It is read only by
    /// `init_dataset_item`, which full mode never calls, so `new_full` does not
    /// build one — see `new_full_versioned`. The two halves of the tuple are
    /// therefore not symmetric: `.1` is always populated, `.0` only in light
    /// mode.
    ///
    /// Call this on a **light-mode** VM (`RandomXVm::new`) when generating a
    /// dataset. Passing a full-mode VM's empty cache to
    /// `RandomXDataset::generate` is a programmer error, and `generate` says so
    /// rather than failing inside its worker threads.
    pub fn cache_and_programs(&self) -> (&[u8], &[SuperscalarProgram; 8]) {
        (&self.cache_memory, &self.ss_programs)
    }

    /// Calculate a RandomX hash using the cached state.
    /// Reuses pre-allocated scratchpad, program, bytecode, and register file buffers.
    pub fn calculate_hash(&mut self, input: &[u8]) -> [u8; 32] {
        let saved_rm = save_rounding_mode();

        // Blake2b-512(input) -> tempHash
        let mut temp_hash = blake2b_512(input);

        // Fill scratchpad (reuse pre-allocated buffer)
        fill_aes_1rx4(
            <&mut [u8; 64]>::try_from(&mut temp_hash[..]).unwrap(),
            &mut self.scratchpad,
        );

        self.nreg = NativeRegisterFile::new();
        set_rounding_mode(0);

        let ds_ref = self.dataset.as_deref();

        // Execute 8 program chains
        for chain in 0..RANDOMX_PROGRAM_COUNT {
            fill_aes_4rx4(
                <&[u8; 64]>::try_from(&temp_hash[..]).unwrap(),
                &mut self.program_bytes,
            );

            execute_vm(
                &mut self.nreg,
                &mut self.scratchpad,
                &self.program_bytes,
                &self.cache_memory,
                &self.ss_programs,
                ds_ref,
                &mut self.bytecode,
                #[cfg(target_arch = "aarch64")]
                self.jit.as_mut(),
                self.version,
                RANDOMX_PROGRAM_ITERATIONS,
                self.use_native_loop,
            );

            if chain < RANDOMX_PROGRAM_COUNT - 1 {
                let reg_bytes = serialize_register_file(&self.nreg);
                temp_hash = blake2b_512(&reg_bytes);
            }
        }

        // Final result: hash the scratchpad with AES
        // If we have a next_input, pipeline the hash with the fill for the next hash
        let aes_hash = hash_aes_1rx4(&self.scratchpad);
        for i in 0..REGISTER_COUNT_FLT {
            let off = i * 16;
            self.nreg.a[i] = (
                f64::from_bits(u64::from_le_bytes(
                    aes_hash[off..off + 8].try_into().unwrap(),
                )),
                f64::from_bits(u64::from_le_bytes(
                    aes_hash[off + 8..off + 16].try_into().unwrap(),
                )),
            );
        }

        let reg_bytes = serialize_register_file(&self.nreg);
        let result: [u8; 32] = blake2b(32, &reg_bytes).try_into().unwrap();

        restore_rounding_mode(saved_rm);
        result
    }

    /// Calculate a RandomX hash while simultaneously filling the scratchpad for the next hash.
    /// `next_input` is the blob for the next hash — its Blake2b-512 seeds the fill.
    /// Returns the hash of `input` (the scratchpad must already be filled from a prior call).
    /// Use `prepare_scratchpad` first, then call this in a loop for pipelined mining.
    pub fn calculate_hash_pipelined(&mut self, next_input: &[u8]) -> [u8; 32] {
        let saved_rm = save_rounding_mode();

        self.nreg = NativeRegisterFile::new();
        set_rounding_mode(0);

        let ds_ref = self.dataset.as_deref();

        // temp_hash was set by prepare_scratchpad or previous pipeline step
        let mut temp_hash = self.pipeline_state;

        // Execute 8 program chains
        for chain in 0..RANDOMX_PROGRAM_COUNT {
            fill_aes_4rx4(
                <&[u8; 64]>::try_from(&temp_hash[..]).unwrap(),
                &mut self.program_bytes,
            );

            execute_vm(
                &mut self.nreg,
                &mut self.scratchpad,
                &self.program_bytes,
                &self.cache_memory,
                &self.ss_programs,
                ds_ref,
                &mut self.bytecode,
                #[cfg(target_arch = "aarch64")]
                self.jit.as_mut(),
                self.version,
                RANDOMX_PROGRAM_ITERATIONS,
                self.use_native_loop,
            );

            if chain < RANDOMX_PROGRAM_COUNT - 1 {
                let reg_bytes = serialize_register_file(&self.nreg);
                temp_hash = blake2b_512(&reg_bytes);
            }
        }

        // Combined hash+fill: hash current scratchpad while filling for next input
        let mut next_temp_hash = blake2b_512(next_input);
        let mut aes_hash = [0u8; 64];
        hash_and_fill_aes_1rx4(
            &mut self.scratchpad,
            &mut aes_hash,
            <&mut [u8; 64]>::try_from(&mut next_temp_hash[..]).unwrap(),
        );
        self.pipeline_state = next_temp_hash;

        for i in 0..REGISTER_COUNT_FLT {
            let off = i * 16;
            self.nreg.a[i] = (
                f64::from_bits(u64::from_le_bytes(
                    aes_hash[off..off + 8].try_into().unwrap(),
                )),
                f64::from_bits(u64::from_le_bytes(
                    aes_hash[off + 8..off + 16].try_into().unwrap(),
                )),
            );
        }

        let reg_bytes = serialize_register_file(&self.nreg);
        let result: [u8; 32] = blake2b(32, &reg_bytes).try_into().unwrap();

        restore_rounding_mode(saved_rm);
        result
    }

    /// Prepare the scratchpad for the first pipelined hash.
    /// Must be called once before the `calculate_hash_pipelined` loop.
    pub fn prepare_scratchpad(&mut self, input: &[u8]) {
        let mut temp_hash = blake2b_512(input);
        fill_aes_1rx4(
            <&mut [u8; 64]>::try_from(&mut temp_hash[..]).unwrap(),
            &mut self.scratchpad,
        );
        self.pipeline_state = temp_hash;
    }

    /// Same as `calculate_hash` but prints timing breakdown for each phase.
    /// Used for profiling only -- call with `cargo test -- --nocapture`.
    #[cfg(test)]
    pub(crate) fn calculate_hash_profiled(&mut self, input: &[u8]) -> [u8; 32] {
        use std::time::Instant;

        let total_start = Instant::now();
        let saved_rm = save_rounding_mode();

        // Phase 1: Blake2b-512 (initial)
        let t = Instant::now();
        let mut temp_hash = blake2b_512(input);
        let blake2b_initial = t.elapsed();

        // Phase 2: fill_aes_1rx4 (scratchpad fill, 2 MiB)
        let t = Instant::now();
        fill_aes_1rx4(
            <&mut [u8; 64]>::try_from(&mut temp_hash[..]).unwrap(),
            &mut self.scratchpad,
        );
        let scratchpad_fill = t.elapsed();

        self.nreg = NativeRegisterFile::new();
        set_rounding_mode(0);

        let ds_ref = self.dataset.as_deref();

        let mut total_fill_aes_4rx4 = std::time::Duration::ZERO;
        let mut total_execute_vm = std::time::Duration::ZERO;
        let mut total_compile = std::time::Duration::ZERO;
        let mut total_blake2b_inter = std::time::Duration::ZERO;

        // Execute 8 program chains
        for chain in 0..RANDOMX_PROGRAM_COUNT {
            // Phase 3: fill_aes_4rx4 (program generation)
            let t = Instant::now();
            fill_aes_4rx4(
                <&[u8; 64]>::try_from(&temp_hash[..]).unwrap(),
                &mut self.program_bytes,
            );
            total_fill_aes_4rx4 += t.elapsed();

            // Phase 4: compile_program (timed separately, extra call)
            let t = Instant::now();
            let mut register_usage = [0i32; REGISTERS_COUNT];
            compile_program(
                &self.program_bytes,
                &mut register_usage,
                &mut self.bytecode,
                self.version.program_size(),
            );
            total_compile += t.elapsed();

            // Phase 5: execute_vm (includes its own compile_program + 2048 iters + dataset)
            let t = Instant::now();
            execute_vm(
                &mut self.nreg,
                &mut self.scratchpad,
                &self.program_bytes,
                &self.cache_memory,
                &self.ss_programs,
                ds_ref,
                &mut self.bytecode,
                #[cfg(target_arch = "aarch64")]
                self.jit.as_mut(),
                self.version,
                RANDOMX_PROGRAM_ITERATIONS,
                self.use_native_loop,
            );
            total_execute_vm += t.elapsed();

            if chain < RANDOMX_PROGRAM_COUNT - 1 {
                let t = Instant::now();
                let reg_bytes = serialize_register_file(&self.nreg);
                temp_hash = blake2b_512(&reg_bytes);
                total_blake2b_inter += t.elapsed();
            }
        }

        // Phase 6: hash_aes_1rx4 (final scratchpad hash)
        let t = Instant::now();
        let aes_hash = hash_aes_1rx4(&self.scratchpad);
        let hash_aes_final = t.elapsed();

        for i in 0..REGISTER_COUNT_FLT {
            let off = i * 16;
            self.nreg.a[i] = (
                f64::from_bits(u64::from_le_bytes(
                    aes_hash[off..off + 8].try_into().unwrap(),
                )),
                f64::from_bits(u64::from_le_bytes(
                    aes_hash[off + 8..off + 16].try_into().unwrap(),
                )),
            );
        }

        // Phase 7: Blake2b (final)
        let t = Instant::now();
        let reg_bytes = serialize_register_file(&self.nreg);
        let result: [u8; 32] = blake2b(32, &reg_bytes).try_into().unwrap();
        let blake2b_final = t.elapsed();

        restore_rounding_mode(saved_rm);

        let total = total_start.elapsed();

        // compile_program is called separately above AND inside execute_vm,
        // so total_compile shows standalone cost; execute_vm includes its own call.
        println!("\n=== RandomX Hash Profile (light mode) ===");
        println!("  1. blake2b_512 (initial)           {:>10.3?}", blake2b_initial);
        println!("  2. fill_aes_1rx4 (scratchpad 2M)   {:>10.3?}", scratchpad_fill);
        println!("  3. fill_aes_4rx4 (x8 programs)     {:>10.3?}", total_fill_aes_4rx4);
        println!("  4. compile_program (x8, standalone) {:>10.3?}", total_compile);
        println!("  5. execute_vm (x8, incl compile)   {:>10.3?}", total_execute_vm);
        println!("  6. hash_aes_1rx4 (final)           {:>10.3?}", hash_aes_final);
        println!("  7. blake2b_512 (x7 inter-chain)    {:>10.3?}", total_blake2b_inter);
        println!("  8. blake2b (final 32B)             {:>10.3?}", blake2b_final);
        println!("  ─────────────────────────────────────────────");
        println!("  TOTAL                              {:>10.3?}", total);
        println!();
        println!("  Breakdown of execute_vm (x8 chains):");
        println!("    compile_program alone:   {:>10.3?} ({:.1}%)",
            total_compile,
            total_compile.as_secs_f64() / total.as_secs_f64() * 100.0);
        println!("    execute_vm (w/ compile): {:>10.3?} ({:.1}%)",
            total_execute_vm,
            total_execute_vm.as_secs_f64() / total.as_secs_f64() * 100.0);
        let vm_loop_only = total_execute_vm.saturating_sub(total_compile);
        println!("    => VM loop + dataset:    {:>10.3?} ({:.1}%)",
            vm_loop_only,
            vm_loop_only.as_secs_f64() / total.as_secs_f64() * 100.0);
        println!();
        let hash_rate = 1.0 / total.as_secs_f64();
        println!("  Estimated single-thread: {:.1} H/s", hash_rate);
        println!("==========================================\n");

        result
    }
}

// ============================================================================
// Native-loop precondition tests
// ============================================================================

/// The four-term guard that decides whether the native loop runs, pinned as a
/// truth table. `has_jit` is the term that had no coverage at all and the term
/// that failed in the field (issue #4): a failed `mmap(MAP_JIT)` is not
/// reproducible in a test, but the predicate's response to it is.
///
/// Deliberately exercised through the pure function rather than through a
/// `RandomXVm`, because reaching `has_dataset = true` on a real VM costs a
/// 2 GiB dataset build.
#[cfg(all(test, target_arch = "aarch64"))]
mod native_loop_guard_tests {
    use super::{RxVersion, native_loop_applies};

    #[test]
    fn every_precondition_is_load_bearing() {
        for &flag in &[false, true] {
            for &version in &[RxVersion::V1, RxVersion::V2] {
                for &ds in &[false, true] {
                    for &jit in &[false, true] {
                        let expected = flag && version == RxVersion::V1 && ds && jit;
                        assert_eq!(
                            native_loop_applies(flag, version, ds, jit),
                            expected,
                            "flag={flag} version={version:?} dataset={ds} jit={jit}"
                        );
                    }
                }
            }
        }
    }

    /// The specific regression: everything asked for and available except the
    /// JIT allocation. Before issue #4 this case reported "on" and ran the
    /// interpreter.
    #[test]
    fn a_failed_jit_allocation_is_not_the_native_loop() {
        assert!(
            !native_loop_applies(true, RxVersion::V1, true, false),
            "a VM whose mmap(MAP_JIT) failed must not report the native loop"
        );
    }
}

/// A VM's own report agrees with its fields. Light mode is the affordable half
/// of this — it has no dataset, so it must never claim the native loop no
/// matter how the switch is set.
#[cfg(test)]
mod native_loop_effective_tests {
    use super::RandomXVm;

    #[test]
    fn light_mode_never_reports_the_native_loop() {
        let mut vm = RandomXVm::new(b"test key 000");
        assert!(
            !vm.native_loop_effective(),
            "light mode has no dataset; the native loop cannot run"
        );
        vm.set_native_loop(true);
        assert!(
            !vm.native_loop_effective(),
            "asking for the native loop must not make a dataset appear"
        );
        vm.set_native_loop(false);
        assert!(!vm.native_loop_effective());
    }
}
