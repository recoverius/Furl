//! NEON equivalents of the operations used by Furl's x86 codecs.
//!
//! The names preserve the lane order and rounding contract of each call site.
//! Most 256-bit operations are two independent NEON operations. Keep the two
//! halves explicit: packing, byte shuffles and horizontal sums stop at byte 16.
//! No fast math or fused operations: the adaptive models also run when decoding.
#![allow(non_camel_case_types)]
use core::arch::aarch64::*;
use core::mem::transmute as cast;

pub type __m128i = uint8x16_t;
pub type __m128 = float32x4_t;
#[derive(Clone, Copy, Debug)]
#[repr(C, align(32))]
pub struct __m256i(__m128i, __m128i);
#[derive(Clone, Copy, Debug)]
#[repr(C, align(32))]
pub struct __m256(__m128, __m128);
#[derive(Clone, Copy, Debug)]
#[repr(C, align(32))]
pub struct __m256d(float64x2_t, float64x2_t);

#[inline(always)]
pub unsafe fn _mm_crc32_u8(c: u32, x: u8) -> u32 {
    __crc32cb(c, x)
}
#[inline(always)]
pub unsafe fn _mm_crc32_u32(c: u32, x: u32) -> u32 {
    __crc32cw(c, x)
}
#[inline(always)]
pub unsafe fn _mm_crc32_u64(c: u64, x: u64) -> u64 {
    __crc32cd(c as u32, x) as u64
}
#[inline(always)]
pub unsafe fn _tzcnt_u64(x: u64) -> u64 {
    x.trailing_zeros().into()
}
#[inline(always)]
pub unsafe fn _blsr_u64(x: u64) -> u64 {
    x & x.wrapping_sub(1)
}
#[inline(always)]
pub unsafe fn _bzhi_u32(x: u32, n: u32) -> u32 {
    x & !u32::MAX.checked_shl(n & 255).unwrap_or(0)
}
#[inline(always)]
pub unsafe fn _bzhi_u64(x: u64, n: u32) -> u64 {
    x & !u64::MAX.checked_shl(n & 255).unwrap_or(0)
}
#[inline(always)]
pub unsafe fn _addcarry_u64(c: u8, a: u64, b: u64, out: &mut u64) -> u8 {
    let v = a as u128 + b as u128 + u128::from(c != 0);
    *out = v as u64;
    (v >> 64) as u8
}
#[inline(always)]
pub fn _mm_pause() {
    core::hint::spin_loop()
}
#[inline(always)]
pub unsafe fn _mm_sfence() {
    core::sync::atomic::fence(core::sync::atomic::Ordering::Release)
}
pub const _MM_HINT_T0: i32 = 3;
pub const _MM_HINT_T1: i32 = 2;
pub const _MM_HINT_ET0: i32 = 7;
#[inline(always)]
pub unsafe fn _mm_prefetch<const H: i32>(p: *const i8) {
    use core::arch::asm;
    match H {
        _MM_HINT_ET0 => asm!("prfm pstl1keep, [{0}]", in(reg) p, options(nostack, preserves_flags, readonly)),
        _MM_HINT_T1 => asm!("prfm pldl2keep, [{0}]", in(reg) p, options(nostack, preserves_flags, readonly)),
        _ => asm!("prfm pldl1keep, [{0}]", in(reg) p, options(nostack, preserves_flags, readonly)),
    }
}

macro_rules! loads {
    ($($name:ident: $p:ty => $v:ty),+ $(,)?) => {$(
        #[inline(always)]
        pub unsafe fn $name(p:*const $p) -> $v {p.cast::<$v>().read_unaligned()}
    )+};
}
loads! {
    _mm_load_si128:__m128i=>__m128i, _mm_loadu_ps:f32=>__m128,
    _mm256_load_si256:__m256i=>__m256i, _mm256_loadu_si256:__m256i=>__m256i,
    _mm256_load_pd:f64=>__m256d, _mm256_loadu_pd:f64=>__m256d,
    _mm256_load_ps:f32=>__m256, _mm256_loadu_ps:f32=>__m256,
}
macro_rules! stores {
    ($($name:ident: $p:ty => $v:ty),+ $(,)?) => {$(
        #[inline(always)]
        pub unsafe fn $name(p:*mut $p, v:$v) {p.cast::<$v>().write_unaligned(v)}
    )+};
}
stores! {
    _mm_store_si128:__m128i=>__m128i,
    _mm256_store_si256:__m256i=>__m256i, _mm256_storeu_si256:__m256i=>__m256i,
    _mm256_stream_si256:__m256i=>__m256i,
    _mm256_store_pd:f64=>__m256d, _mm256_storeu_pd:f64=>__m256d, _mm256_store_ps:f32=>__m256,
}
#[inline(always)]
pub unsafe fn _mm_loadl_epi64(p: *const __m128i) -> __m128i {
    _mm_cvtsi64_si128(p.cast::<i64>().read_unaligned())
}

macro_rules! splat {
    ($($name:ident : $t:ty => $v:ty, $n:literal);+ $(;)?) => {$(
        #[inline(always)]
        pub unsafe fn $name(x:$t)->$v {cast([x;$n])}
    )+};
}
splat! {
    _mm_set1_epi8:i8=>__m128i,16; _mm_set1_epi16:i16=>__m128i,8; _mm_set1_epi32:i32=>__m128i,4;
    _mm_set1_ps:f32=>__m128,4;
    _mm256_set1_epi8:i8=>__m256i,32; _mm256_set1_epi16:i16=>__m256i,16; _mm256_set1_epi32:i32=>__m256i,8;
    _mm256_set1_epi64x:i64=>__m256i,4; _mm256_set1_ps:f32=>__m256,8; _mm256_set1_pd:f64=>__m256d,4;
}
macro_rules! ordered {
    ($name:ident, $t:ty, $v:ty, $($x:ident),+) => {
        #[inline(always)]
        pub unsafe fn $name($($x:$t),+) -> $v {cast([$($x),+])}
    };
}
ordered!(_mm_setr_epi8, i8, __m128i, a, b, c, d, e, f, g, h, i, j, k, l, m, n, o, p);
ordered!(_mm_setr_epi16, i16, __m128i, a, b, c, d, e, f, g, h);
ordered!(_mm_setr_epi32, i32, __m128i, a, b, c, d);
ordered!(_mm_setr_ps, f32, __m128, a, b, c, d);
ordered!(
    _mm256_setr_epi8,
    i8,
    __m256i,
    a,
    b,
    c,
    d,
    e,
    f,
    g,
    h,
    i,
    j,
    k,
    l,
    m,
    n,
    o,
    p,
    q,
    r,
    s,
    t,
    u,
    v,
    w,
    x,
    y,
    z,
    aa,
    ab,
    ac,
    ad,
    ae,
    af
);
ordered!(_mm256_setr_epi32, i32, __m256i, a, b, c, d, e, f, g, h);
ordered!(_mm256_setr_ps, f32, __m256, a, b, c, d, e, f, g, h);
ordered!(_mm256_setr_pd, f64, __m256d, a, b, c, d);

#[inline(always)]
pub unsafe fn _mm_setzero_si128() -> __m128i {
    vdupq_n_u8(0)
}
#[inline(always)]
pub unsafe fn _mm_setzero_ps() -> __m128 {
    vdupq_n_f32(0.)
}
#[inline(always)]
pub unsafe fn _mm256_setzero_si256() -> __m256i {
    _mm256_set1_epi8(0)
}
#[inline(always)]
pub unsafe fn _mm256_setzero_ps() -> __m256 {
    _mm256_set1_ps(0.)
}
#[inline(always)]
pub unsafe fn _mm256_setzero_pd() -> __m256d {
    _mm256_set1_pd(0.)
}
#[inline(always)]
pub unsafe fn _mm_set_ss(v: f32) -> __m128 {
    cast([v, 0., 0., 0.])
}
#[inline(always)]
pub unsafe fn _mm_set_sd(v: f64) -> float64x2_t {
    cast([v, 0.])
}
#[inline(always)]
pub unsafe fn _mm_cvtsi32_si128(v: i32) -> __m128i {
    cast([v, 0, 0, 0])
}
#[inline(always)]
pub unsafe fn _mm_cvtsi64_si128(v: i64) -> __m128i {
    cast([v, 0])
}
#[inline(always)]
pub unsafe fn _mm_cvtsi128_si32(v: __m128i) -> i32 {
    vgetq_lane_s32::<0>(cast(v))
}
#[inline(always)]
pub unsafe fn _mm_cvtsi128_si64(v: __m128i) -> i64 {
    vgetq_lane_s64::<0>(cast(v))
}
#[inline(always)]
pub unsafe fn _mm_insert_epi32<const N: i32>(v: __m128i, x: i32) -> __m128i {
    cast(vsetq_lane_s32::<N>(x, cast(v)))
}
#[inline(always)]
pub unsafe fn _mm_extract_epi64<const N: i32>(v: __m128i) -> i64 {
    vgetq_lane_s64::<N>(cast(v))
}
#[inline(always)]
pub unsafe fn _mm256_broadcast_sd(v: &f64) -> __m256d {
    _mm256_set1_pd(*v)
}
#[inline(always)]
pub unsafe fn _mm256_broadcast_ss(v: &f32) -> __m256 {
    _mm256_set1_ps(*v)
}
#[inline(always)]
pub unsafe fn _mm256_broadcastss_ps(v: __m128) -> __m256 {
    _mm256_set1_ps(_mm_cvtss_f32(v))
}
#[inline(always)]
pub unsafe fn _mm256_broadcastw_epi16(v: __m128i) -> __m256i {
    _mm256_set1_epi16(vgetq_lane_s16::<0>(cast(v)))
}
#[inline(always)]
pub unsafe fn _mm256_broadcastsi128_si256(v: __m128i) -> __m256i {
    __m256i(v, v)
}
#[inline(always)]
pub unsafe fn _mm256_zextsi128_si256(v: __m128i) -> __m256i {
    __m256i(v, _mm_setzero_si128())
}
#[inline(always)]
pub unsafe fn _mm256_castps128_ps256(v: __m128) -> __m256 {
    __m256(v, _mm_setzero_ps())
}
#[inline(always)]
pub unsafe fn _mm256_castps256_ps128(v: __m256) -> __m128 {
    v.0
}
#[inline(always)]
pub unsafe fn _mm256_castsi256_si128(v: __m256i) -> __m128i {
    v.0
}
#[inline(always)]
pub unsafe fn _mm256_extracti128_si256<const N: i32>(v: __m256i) -> __m128i {
    if N == 0 { v.0 } else { v.1 }
}
#[inline(always)]
pub unsafe fn _mm256_extractf128_ps<const N: i32>(v: __m256) -> __m128 {
    if N == 0 { v.0 } else { v.1 }
}
#[inline(always)]
pub unsafe fn _mm256_insertf128_ps<const N: i32>(a: __m256, b: __m128) -> __m256 {
    if N == 0 { __m256(b, a.1) } else { __m256(a.0, b) }
}
macro_rules! reinterpret {
    ($($name:ident: $t:ty => $v:ty),+ $(,)?) => {$(
        #[inline(always)]
        pub unsafe fn $name(a:$t)->$v {cast(a)}
    )+};
}
reinterpret! {
    _mm_castsi128_ps:__m128i=>__m128, _mm256_castps_si256:__m256=>__m256i,
    _mm256_castsi256_ps:__m256i=>__m256, _mm256_castpd_si256:__m256d=>__m256i,
    _mm256_castsi256_pd:__m256i=>__m256d,
}

// Operate on the same bits at different lane widths. Each cast here is
// between equally sized, fully initialized SIMD registers.
macro_rules! binary {
    ($($name:ident => $op:ident),+ $(,)?) => {$(
        #[inline(always)]
        #[allow(clippy::useless_transmute)] // generic register views can already be byte vectors
        pub unsafe fn $name(a:__m128i,b:__m128i)->__m128i {cast($op(cast(a),cast(b)))}
    )+};
}
binary! {
    _mm_add_epi8=>vaddq_u8, _mm_add_epi16=>vaddq_u16, _mm_add_epi32=>vaddq_u32,
    _mm_sub_epi8=>vsubq_u8, _mm_sub_epi32=>vsubq_u32, _mm_and_si128=>vandq_u8,
    _mm_or_si128=>vorrq_u8, _mm_avg_epu16=>vrhaddq_u16, _mm_cmpeq_epi8=>vceqq_u8,
    _mm_cmpeq_epi32=>vceqq_u32, _mm_cmpgt_epi8=>vcgtq_s8,
    _mm_unpacklo_epi16=>vzip1q_u16, _mm_unpacklo_epi64=>vzip1q_u64, _mm_unpackhi_epi64=>vzip2q_u64,
}
macro_rules! pairs {
    ($($name:ident => $op:ident),+ $(,)?) => {$(
        #[inline(always)]
        #[allow(clippy::useless_transmute)] // generic register views can already be byte vectors
        pub unsafe fn $name(a:__m256i,b:__m256i)->__m256i {
            __m256i(cast($op(cast(a.0),cast(b.0))),cast($op(cast(a.1),cast(b.1))))
        }
    )+};
}
pairs! {
    _mm256_add_epi8=>vaddq_u8, _mm256_add_epi16=>vaddq_u16, _mm256_add_epi32=>vaddq_u32,
    _mm256_add_epi64=>vaddq_u64, _mm256_adds_epu8=>vqaddq_u8, _mm256_adds_epu16=>vqaddq_u16,
    _mm256_sub_epi8=>vsubq_u8, _mm256_sub_epi16=>vsubq_u16, _mm256_sub_epi32=>vsubq_u32,
    _mm256_and_si256=>vandq_u8, _mm256_or_si256=>vorrq_u8, _mm256_xor_si256=>veorq_u8,
    _mm256_cmpeq_epi8=>vceqq_u8, _mm256_cmpeq_epi16=>vceqq_u16, _mm256_cmpeq_epi32=>vceqq_u32,
    _mm256_cmpgt_epi8=>vcgtq_s8, _mm256_cmpgt_epi16=>vcgtq_s16, _mm256_cmpgt_epi32=>vcgtq_s32,
    _mm256_cmpgt_epi64=>vcgtq_s64, _mm256_max_epi32=>vmaxq_s32, _mm256_avg_epu16=>vrhaddq_u16,
    _mm256_max_epu8=>vmaxq_u8, _mm256_max_epu16=>vmaxq_u16, _mm256_max_epu32=>vmaxq_u32,
    _mm256_min_epu8=>vminq_u8, _mm256_min_epu16=>vminq_u16, _mm256_min_epu32=>vminq_u32,
    _mm256_mullo_epi16=>vmulq_u16, _mm256_mullo_epi32=>vmulq_u32, _mm256_mulhi_epu16=>_mm_mulhi_epu16,
    _mm256_unpackhi_epi16=>vzip2q_u16, _mm256_unpacklo_epi16=>vzip1q_u16,
    _mm256_shuffle_epi8=>_mm_shuffle_epi8, _mm256_packs_epi32=>_mm_packs_epi32,
    _mm256_packus_epi32=>_mm_packus_epi32, _mm256_packs_epi16=>packs, _mm256_packus_epi16=>packus,
    _mm256_mul_epu32=>even_product, _mm256_madd_epi16=>multiply_add, _mm256_sad_epu8=>sad,
    _mm256_mulhrs_epi16=>rounded_product,
}
#[inline(always)]
pub unsafe fn _mm256_andnot_si256(a: __m256i, b: __m256i) -> __m256i {
    __m256i(vbicq_u8(b.0, a.0), vbicq_u8(b.1, a.1))
}
#[inline(always)]
pub unsafe fn _mm256_abs_epi8(a: __m256i) -> __m256i {
    __m256i(cast(vabsq_s8(cast(a.0))), cast(vabsq_s8(cast(a.1))))
}
#[inline(always)]
pub unsafe fn _mm256_abs_epi16(a: __m256i) -> __m256i {
    __m256i(cast(vabsq_s16(cast(a.0))), cast(vabsq_s16(cast(a.1))))
}
#[inline(always)]
pub unsafe fn _mm_mulhi_epu16(a: __m128i, b: __m128i) -> __m128i {
    let (a, b) = (cast(a), cast(b));
    let lo = vmull_u16(vget_low_u16(a), vget_low_u16(b));
    let hi = vmull_high_u16(a, b);
    cast(vuzp2q_u16(cast(lo), cast(hi)))
}
#[inline(always)]
unsafe fn even_product(a: uint32x4_t, b: uint32x4_t) -> uint64x2_t {
    vmull_u32(vmovn_u64(cast(a)), vmovn_u64(cast(b)))
}
#[inline(always)]
unsafe fn multiply_add(a: int16x8_t, b: int16x8_t) -> int32x4_t {
    vpaddq_s32(vmull_s16(vget_low_s16(a), vget_low_s16(b)), vmull_high_s16(a, b))
}
#[inline(always)]
unsafe fn rounded_product(a: int16x8_t, b: int16x8_t) -> int16x8_t {
    // vqrdmulhq would saturate instead of wrapping for MIN * MIN.
    let low = vmull_s16(vget_low_s16(a), vget_low_s16(b));
    vrshrn_high_n_s32::<15>(vrshrn_n_s32::<15>(low), vmull_high_s16(a, b))
}
#[inline(always)]
unsafe fn sad(a: uint8x16_t, b: uint8x16_t) -> uint64x2_t {
    vpaddlq_u32(vpaddlq_u16(vpaddlq_u8(vabdq_u8(a, b))))
}
#[inline(always)]
pub unsafe fn _mm_packs_epi32(a: __m128i, b: __m128i) -> __m128i {
    cast(vqmovn_high_s32(vqmovn_s32(cast(a)), cast(b)))
}
#[inline(always)]
pub unsafe fn _mm_packus_epi32(a: __m128i, b: __m128i) -> __m128i {
    cast(vqmovun_high_s32(vqmovun_s32(cast(a)), cast(b)))
}
#[inline(always)]
unsafe fn packs(a: int16x8_t, b: int16x8_t) -> int8x16_t {
    vqmovn_high_s16(vqmovn_s16(a), b)
}
#[inline(always)]
unsafe fn packus(a: int16x8_t, b: int16x8_t) -> uint8x16_t {
    vqmovun_high_s16(vqmovun_s16(a), b)
}

#[inline(always)]
pub unsafe fn _mm256_cvtepi16_epi32(a: __m128i) -> __m256i {
    __m256i(cast(vmovl_s16(vget_low_s16(cast(a)))), cast(vmovl_high_s16(cast(a))))
}
#[inline(always)]
pub unsafe fn _mm256_cvtepu16_epi32(a: __m128i) -> __m256i {
    __m256i(cast(vmovl_u16(vget_low_u16(cast(a)))), cast(vmovl_high_u16(cast(a))))
}
#[inline(always)]
pub unsafe fn _mm256_cvtepu8_epi16(a: __m128i) -> __m256i {
    __m256i(cast(vmovl_u8(vget_low_u8(a))), cast(vmovl_high_u8(a)))
}
#[inline(always)]
pub unsafe fn _mm256_cvtepu8_epi32(a: __m128i) -> __m256i {
    _mm256_cvtepu16_epi32(cast(vmovl_u8(vget_low_u8(a))))
}

// The codecs use only immediate shifts strictly inside each lane's width.
macro_rules! shifts {
    ($($name:ident => $op:ident),+ $(,)?) => {$(
        #[inline(always)]
        pub unsafe fn $name<const N:i32>(x:__m256i)->__m256i {
            __m256i(cast($op::<N>(cast(x.0))),cast($op::<N>(cast(x.1))))
        }
    )+};
}
shifts! {
    _mm256_slli_epi32=>vshlq_n_u32, _mm256_slli_epi64=>vshlq_n_u64,
    _mm256_srli_epi16=>vshrq_n_u16, _mm256_srli_epi32=>vshrq_n_u32, _mm256_srli_epi64=>vshrq_n_u64,
    _mm256_srai_epi16=>vshrq_n_s16,
}
#[inline(always)]
pub unsafe fn _mm256_sra_epi16(a: __m256i, n: __m128i) -> __m256i {
    let shift = vdupq_n_s16(-((_mm_cvtsi128_si64(n) as u64).min(15) as i16));
    __m256i(cast(vshlq_s16(cast(a.0), shift)), cast(vshlq_s16(cast(a.1), shift)))
}
#[inline(always)]
pub unsafe fn _mm_srli_epi32<const N: i32>(a: __m128i) -> __m128i {
    cast(vshrq_n_u32::<N>(cast(a)))
}
#[inline(always)]
pub unsafe fn _mm_srli_si128<const N: i32>(a: __m128i) -> __m128i {
    vextq_u8::<N>(a, _mm_setzero_si128())
}
#[inline(always)]
pub unsafe fn _mm256_alignr_epi8<const N: i32>(a: __m256i, b: __m256i) -> __m256i {
    __m256i(vextq_u8::<N>(b.0, a.0), vextq_u8::<N>(b.1, a.1))
}

#[inline(always)]
pub unsafe fn _mm_shuffle_epi8(a: __m128i, b: __m128i) -> __m128i {
    // Bit 7 means zero. Ignore bits 4..6, even if set.
    vqtbl1q_u8(a, vandq_u8(b, vdupq_n_u8(0x8f)))
}
#[inline(always)]
pub unsafe fn _mm_shuffle_epi32<const N: i32>(a: __m128i) -> __m128i {
    let a: [u32; 4] = cast(a);
    cast(core::array::from_fn::<_, 4, _>(|i| a[(N as usize >> (i * 2)) & 3]))
}
#[inline(always)]
pub unsafe fn _mm256_shuffle_epi32<const N: i32>(a: __m256i) -> __m256i {
    __m256i(_mm_shuffle_epi32::<N>(a.0), _mm_shuffle_epi32::<N>(a.1))
}
#[inline(always)]
pub unsafe fn _mm256_blend_epi16<const N: i32>(a: __m256i, b: __m256i) -> __m256i {
    let mask: __m128i = cast(core::array::from_fn::<_, 8, _>(|i| if N & (1 << i) != 0 { u16::MAX } else { 0 }));
    __m256i(vbslq_u8(mask, b.0, a.0), vbslq_u8(mask, b.1, a.1))
}
#[inline(always)]
pub unsafe fn _mm256_blendv_epi8(a: __m256i, b: __m256i, mask: __m256i) -> __m256i {
    let m = |x| vcltzq_s8(cast(x));
    __m256i(vbslq_u8(m(mask.0), b.0, a.0), vbslq_u8(m(mask.1), b.1, a.1))
}
#[inline(always)]
pub unsafe fn _mm256_permute2x128_si256<const N: i32>(a: __m256i, b: __m256i) -> __m256i {
    let lane = |n: i32| if n & 8 != 0 { _mm_setzero_si128() } else { [a.0, a.1, b.0, b.1][(n & 3) as usize] };
    __m256i(lane(N), lane(N >> 4))
}
#[inline(always)]
pub unsafe fn _mm256_permute4x64_epi64<const N: i32>(a: __m256i) -> __m256i {
    let a: [u64; 4] = cast(a);
    cast(core::array::from_fn::<_, 4, _>(|i| a[(N as usize >> (i * 2)) & 3]))
}
#[inline(always)]
pub unsafe fn _mm256_permutevar8x32_epi32(a: __m256i, b: __m256i) -> __m256i {
    // Translate each dword index into four consecutive byte indices.
    let part = |x| {
        let lanes = vandq_u32(cast(x), vdupq_n_u32(7));
        let offsets = vaddq_u32(vmulq_n_u32(lanes, 0x04040404), vdupq_n_u32(0x03020100));
        vqtbl2q_u8(uint8x16x2_t(a.0, a.1), cast(offsets))
    };
    __m256i(part(b.0), part(b.1))
}

#[inline(always)]
unsafe fn sign_weights(a: __m128i) -> __m128i {
    vandq_u8(vcltzq_s8(cast(a)), cast([0x8040201008040201u64; 2]))
}
#[inline(always)]
pub unsafe fn _mm_movemask_epi8(a: __m128i) -> i32 {
    let bits = sign_weights(a);
    let sums = vpaddq_u8(bits, bits);
    let sums = vpaddq_u8(sums, sums);
    vgetq_lane_u16::<0>(cast(vpaddq_u8(sums, sums))) as i32
}
#[inline(always)]
pub unsafe fn _mm256_movemask_epi8(a: __m256i) -> i32 {
    // Pairwise add already concatenates the two halves. Finish reducing
    // both in one register and read out four bytes in input order.
    let sums = vpaddq_u8(sign_weights(a.0), sign_weights(a.1));
    let sums = vpaddq_u8(sums, sums);
    vgetq_lane_s32::<0>(cast(vpaddq_u8(sums, sums)))
}

/// Index of the first true 16-bit comparison lane, or 16 when none match.
/// Each lane is all ones or all zeros. Narrow to one byte per lane, then
/// take the middle eight bits of each byte pair. This leaves four bits per
/// lane in a single scalar, without constructing two x86 byte masks.
#[inline(always)]
pub unsafe fn first_true_epi16(mask: __m256i) -> u32 {
    let bytes = vmovn_high_u16(vmovn_u16(cast(mask.0)), cast(mask.1));
    let nibbles = vshrn_n_u16::<4>(cast(bytes));
    vget_lane_u64::<0>(cast(nibbles)).trailing_zeros() >> 2
}

#[inline(always)]
pub unsafe fn _mm256_testz_si256(a: __m256i, b: __m256i) -> i32 {
    let v = _mm256_and_si256(a, b);
    i32::from(vmaxvq_u8(vorrq_u8(v.0, v.1)) == 0)
}
#[inline(always)]
pub unsafe fn _mm_minpos_epu16(a: __m128i) -> __m128i {
    let v: uint16x8_t = cast(a);
    let min = vminvq_u16(v);
    let found = vceqq_u16(v, vdupq_n_u16(min));
    let first = vminvq_u16(vornq_u16(cast([0u16, 1, 2, 3, 4, 5, 6, 7]), found));
    cast([min, first, 0, 0, 0, 0, 0, 0])
}

macro_rules! float {
    ($($name:ident : $v:ident => $op:ident),+ $(,)?) => {$(
        #[inline(always)]
        pub unsafe fn $name(a:$v,b:$v)->$v {$v($op(a.0,b.0),$op(a.1,b.1))}
    )+};
}
float! {
    _mm256_add_ps:__m256=>vaddq_f32, _mm256_sub_ps:__m256=>vsubq_f32, _mm256_mul_ps:__m256=>vmulq_f32,
    _mm256_add_pd:__m256d=>vaddq_f64, _mm256_sub_pd:__m256d=>vsubq_f64, _mm256_mul_pd:__m256d=>vmulq_f64,
    _mm256_div_pd:__m256d=>vdivq_f64, _mm256_hadd_pd:__m256d=>vpaddq_f64,
    _mm256_unpacklo_pd:__m256d=>vzip1q_f64, _mm256_unpackhi_pd:__m256d=>vzip2q_f64,
    _mm256_min_ps:__m256=>min_ps, _mm256_min_pd:__m256d=>min_pd, _mm256_max_pd:__m256d=>max_pd,
}
// x86 selects the right operand on unordered comparisons and ties.
#[inline(always)]
unsafe fn min_ps(a: __m128, b: __m128) -> __m128 {
    vbslq_f32(vcltq_f32(a, b), a, b)
}
#[inline(always)]
unsafe fn min_pd(a: float64x2_t, b: float64x2_t) -> float64x2_t {
    vbslq_f64(vcltq_f64(a, b), a, b)
}
#[inline(always)]
unsafe fn max_pd(a: float64x2_t, b: float64x2_t) -> float64x2_t {
    vbslq_f64(vcgtq_f64(a, b), a, b)
}
pub const _CMP_GT_OQ: i32 = 30;
#[inline(always)]
pub unsafe fn _mm256_cmp_pd<const N: i32>(a: __m256d, b: __m256d) -> __m256d {
    const { assert!(N == _CMP_GT_OQ) };
    __m256d(cast(vcgtq_f64(a.0, b.0)), cast(vcgtq_f64(a.1, b.1)))
}
#[inline(always)]
pub unsafe fn _mm256_and_pd(a: __m256d, b: __m256d) -> __m256d {
    cast(_mm256_and_si256(cast(a), cast(b)))
}
#[inline(always)]
pub unsafe fn _mm256_or_pd(a: __m256d, b: __m256d) -> __m256d {
    cast(_mm256_or_si256(cast(a), cast(b)))
}
#[inline(always)]
pub unsafe fn _mm256_and_ps(a: __m256, b: __m256) -> __m256 {
    cast(_mm256_and_si256(cast(a), cast(b)))
}
#[inline(always)]
pub unsafe fn _mm256_andnot_ps(a: __m256, b: __m256) -> __m256 {
    cast(_mm256_andnot_si256(cast(a), cast(b)))
}
#[inline(always)]
pub unsafe fn _mm256_xor_ps(a: __m256, b: __m256) -> __m256 {
    cast(_mm256_xor_si256(cast(a), cast(b)))
}
#[inline(always)]
pub unsafe fn _mm_add_ps(a: __m128, b: __m128) -> __m128 {
    vaddq_f32(a, b)
}
#[inline(always)]
pub unsafe fn _mm_mul_ps(a: __m128, b: __m128) -> __m128 {
    vmulq_f32(a, b)
}
#[inline(always)]
pub unsafe fn _mm_sub_ps(a: __m128, b: __m128) -> __m128 {
    vsubq_f32(a, b)
}
#[inline(always)]
pub unsafe fn _mm_cvtss_f32(a: __m128) -> f32 {
    vgetq_lane_f32::<0>(a)
}
#[inline(always)]
pub unsafe fn _mm256_cvtss_f32(a: __m256) -> f32 {
    _mm_cvtss_f32(a.0)
}
#[inline(always)]
pub unsafe fn _mm256_cvtsd_f64(a: __m256d) -> f64 {
    vgetq_lane_f64::<0>(a.0)
}
#[inline(always)]
pub unsafe fn _mm_add_ss(a: __m128, b: __m128) -> __m128 {
    vsetq_lane_f32::<0>(_mm_cvtss_f32(a) + _mm_cvtss_f32(b), a)
}
#[inline(always)]
pub unsafe fn _mm_div_ss(a: __m128, b: __m128) -> __m128 {
    vsetq_lane_f32::<0>(_mm_cvtss_f32(a) / _mm_cvtss_f32(b), a)
}
#[inline(always)]
pub unsafe fn _mm_min_ss(a: __m128, b: __m128) -> __m128 {
    if _mm_cvtss_f32(a) < _mm_cvtss_f32(b) { a } else { vsetq_lane_f32::<0>(_mm_cvtss_f32(b), a) }
}
#[inline(always)]
pub unsafe fn _mm_max_ss(a: __m128, b: __m128) -> __m128 {
    if _mm_cvtss_f32(a) > _mm_cvtss_f32(b) { a } else { vsetq_lane_f32::<0>(_mm_cvtss_f32(b), a) }
}
#[inline(always)]
pub unsafe fn _mm_cvtepi32_ps(a: __m128i) -> __m128 {
    vcvtq_f32_s32(cast(a))
}
#[inline(always)]
pub unsafe fn _mm256_cvtepi32_ps(a: __m256i) -> __m256 {
    __m256(_mm_cvtepi32_ps(a.0), _mm_cvtepi32_ps(a.1))
}
#[inline(always)]
pub unsafe fn _mm256_cvtps_pd(a: __m128) -> __m256d {
    __m256d(vcvt_f64_f32(vget_low_f32(a)), vcvt_high_f64_f32(a))
}
// x86 returns INT_MIN for NaNs and overflow. ARM clamps negative
// overflow to INT_MIN already, but positive overflow and NaNs differ.
#[inline(always)]
unsafe fn narrow(a: __m128, nearest: bool) -> __m128i {
    let v = if nearest { vcvtnq_s32_f32(a) } else { vcvtq_s32_f32(a) };
    cast(vbslq_s32(vcltq_f32(a, vdupq_n_f32(2147483648.)), v, vdupq_n_s32(i32::MIN)))
}
#[inline(always)]
pub unsafe fn _mm_cvttps_epi32(a: __m128) -> __m128i {
    narrow(a, false)
}
#[inline(always)]
pub unsafe fn _mm256_cvttps_epi32(a: __m256) -> __m256i {
    __m256i(narrow(a.0, false), narrow(a.1, false))
}
#[inline(always)]
pub unsafe fn _mm256_cvtps_epi32(a: __m256) -> __m256i {
    __m256i(narrow(a.0, true), narrow(a.1, true))
}
#[inline(always)]
pub unsafe fn _mm_cvtss_si32(a: __m128) -> i32 {
    _mm_cvtsi128_si32(narrow(a, true))
}
#[inline(always)]
pub unsafe fn _mm_cvtsd_si32(a: float64x2_t) -> i32 {
    let v = vgetq_lane_f64::<0>(a).round_ties_even();
    if v < 2147483648. { v as i32 } else { i32::MIN }
}
#[inline(always)]
pub unsafe fn _mm_movehl_ps(a: __m128, b: __m128) -> __m128 {
    vcombine_f32(vget_high_f32(b), vget_high_f32(a))
}
#[inline(always)]
pub unsafe fn _mm_shuffle_ps<const N: i32>(a: __m128, b: __m128) -> __m128 {
    let (a, b): ([f32; 4], [f32; 4]) = (cast(a), cast(b));
    let n = N as usize;
    cast([a[n & 3], a[(n >> 2) & 3], b[(n >> 4) & 3], b[(n >> 6) & 3]])
}
#[inline(always)]
pub unsafe fn _mm256_permutevar8x32_ps(a: __m256, b: __m256i) -> __m256 {
    cast(_mm256_permutevar8x32_epi32(cast(a), b))
}
#[inline(always)]
pub unsafe fn _mm256_permute2f128_pd<const N: i32>(a: __m256d, b: __m256d) -> __m256d {
    cast(_mm256_permute2x128_si256::<N>(cast(a), cast(b)))
}
#[inline(always)]
pub unsafe fn _mm256_permute4x64_pd<const N: i32>(a: __m256d) -> __m256d {
    cast(_mm256_permute4x64_epi64::<N>(cast(a)))
}
#[inline(always)]
pub unsafe fn _mm256_shuffle_pd<const N: i32>(a: __m256d, b: __m256d) -> __m256d {
    let (a, b): ([f64; 4], [f64; 4]) = (cast(a), cast(b));
    let n = N as usize;
    cast([a[n & 1], b[(n >> 1) & 1], a[2 + ((n >> 2) & 1)], b[2 + ((n >> 3) & 1)]])
}
#[inline(always)]
pub unsafe fn _mm256_permute_pd<const N: i32>(a: __m256d) -> __m256d {
    _mm256_shuffle_pd::<N>(a, a)
}
#[inline(always)]
pub unsafe fn _mm256_blend_pd<const N: i32>(a: __m256d, b: __m256d) -> __m256d {
    let (a, b): ([f64; 4], [f64; 4]) = (cast(a), cast(b));
    cast(core::array::from_fn::<_, 4, _>(|i| if N & (1 << i) != 0 { b[i] } else { a[i] }))
}
#[inline(always)]
pub unsafe fn _mm256_blend_ps<const N: i32>(a: __m256, b: __m256) -> __m256 {
    let (a, b): ([f32; 8], [f32; 8]) = (cast(a), cast(b));
    cast(core::array::from_fn::<_, 8, _>(|i| if N & (1 << i) != 0 { b[i] } else { a[i] }))
}
#[inline(always)]
pub unsafe fn _mm_movemask_ps(a: __m128) -> i32 {
    vaddvq_u32(vandq_u32(vcltzq_s32(cast(a)), cast([1u32, 2, 4, 8]))) as i32
}
#[inline(always)]
pub unsafe fn _mm256_movemask_ps(a: __m256) -> i32 {
    _mm_movemask_ps(a.0) | (_mm_movemask_ps(a.1) << 4)
}
#[inline(always)]
pub unsafe fn _mm256_movemask_pd(a: __m256d) -> i32 {
    let hi = vuzp2q_u32(cast(a.0), cast(a.1));
    _mm_movemask_ps(cast(hi))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_true_matches_all_comparison_masks() {
        for mask in 0..=u16::MAX {
            let lanes: [u16; 16] = core::array::from_fn(|i| if mask & (1 << i) == 0 { 0 } else { u16::MAX });
            let actual = unsafe { first_true_epi16(cast(lanes)) };
            assert_eq!(actual, mask.trailing_zeros(), "mask {mask:016b}");
        }
    }

    #[test]
    fn both_halves_of_byte_mask_keep_their_order() {
        for low in 0..=u16::MAX {
            let mask = u32::from(low) | (u32::from(!low.rotate_left(5)) << 16);
            let bytes: [u8; 32] = core::array::from_fn(|i| ((mask >> i) as u8 & 1) << 7 | i as u8);
            assert_eq!(unsafe { _mm256_movemask_epi8(cast(bytes)) } as u32, mask);
        }
    }

    #[test]
    fn bits_are_numbered_from_the_lowest_byte() {
        unsafe {
            for i in 0..32 {
                let mut bytes = [0u8; 32];
                bytes[i] = 128;
                let x: __m256i = cast(bytes);
                assert_eq!(_mm256_movemask_epi8(x) as u32, 1 << i);
                assert_eq!(_mm256_movemask_ps(cast(x)), if i % 4 == 3 { 1 << (i / 4) } else { 0 });
                assert_eq!(_mm256_movemask_pd(cast(x)), if i % 8 == 7 { 1 << (i / 8) } else { 0 });
            }
        }
    }

    #[test]
    fn byte_shuffles_do_not_cross_the_middle() {
        let bytes: [u8; 32] = core::array::from_fn(|i| i as u8 + 1);
        for n in 0..=255u8 {
            let got: [u8; 32] = unsafe { cast(_mm256_shuffle_epi8(cast(bytes), _mm256_set1_epi8(n as i8))) };
            assert_eq!(got, core::array::from_fn(|i| if n >= 128 { 0 } else { bytes[(i & 16) + (n as usize & 15)] }));
        }
    }

    #[test]
    fn products_round_and_wrap_like_the_original_codec() {
        for b in [i16::MIN, -32767, -1, 0, 1, 16384, 32767] {
            for i in (0..=65535).step_by(16) {
                let a: [i16; 16] = core::array::from_fn(|j| (i + j) as i16);
                let rounded: [i16; 16] = unsafe { cast(_mm256_mulhrs_epi16(cast(a), _mm256_set1_epi16(b))) };
                assert_eq!(rounded, a.map(|x| ((i32::from(x) * i32::from(b) + 16384) >> 15) as i16));
                let high: [u16; 16] = unsafe { cast(_mm256_mulhi_epu16(cast(a), _mm256_set1_epi16(b))) };
                assert_eq!(high, a.map(|x| ((u32::from(x as u16) * u32::from(b as u16)) >> 16) as u16));
            }
        }
    }
    #[test]
    fn invalid_conversions_and_ties() {
        let x = [0.5f32, 1.5, 2.5, -1.5, f32::INFINITY, f32::NEG_INFINITY, f32::NAN, 2147483648.];
        let got: [i32; 8] = unsafe { cast(_mm256_cvtps_epi32(cast(x))) };
        assert_eq!(&got[..4], &[0, 2, 2, -2]);
        assert_eq!(got[4..], [i32::MIN; 4]);
    }
}
