/*
 * Copyright (c) 2019-2026 WangBin <wbsecg1 at gmail.com>
 * AI participated
 */
#pragma once
#include "global.h"
#include <type_traits>

MDK_NS_BEGIN
// https://en.wikipedia.org/wiki/NTSC#SMPTE_C
// Described in ISO 23001-8:2016
// https://color.org/chardata/rgb/rgb_registry.xalter  including icc
// https://w3c.github.io/webcodecs/#videocolorspace
class ColorSpace { // from chrome media
public:
// defined by the "Colour primaries" section of ISO/IEC 23001-8:2016 and H.273
    enum class Primary : uint8_t {
        INVALID = 0,
        BT709 = 1, // The color primaries gamut for HD video. bt1886 trc. Same as sRGB
        UNSPECIFIED = 2,
        RESERVED = 3,
        BT470M = 4,
        BT470BG = 5, // also ITU-R BT601-6 625 / ITU-R BT1358 625 / ITU-R BT1700 625 PAL & SECAM
        SMPTE170M = 6, // also ITU-R BT601-6 525 / ITU-R BT1358 525 / ITU-R BT1700 NTSC
        SMPTE240M = 7, // functionally identical to SMPTE170M
        FILM = 8,
        BT2100 = 9, // ITU-R BT.2100
        BT2020 = BT2100,
        XYZ = 10, // D50
        SMPTEST428_1 = XYZ, // CIE 1931 XYZ
        DCI_P3 = 11, // SMPTE ST 431-2 (2011) / DCI P3
        SMPTEST431_2 = DCI_P3,
        P3_D65 = 12, // SMPTE ST 432-1 (2010) / P3 D65 / Display P3
        SMPTEST432_1 = P3_D65,
        EBU_3213_E = 22, //The color primaries gamut for PAL video
        JEDEC_P22 = EBU_3213_E,
        // SMPTE_C // The color primaries gamut for standard-definition video
        BWG = 64, // Blackmagic Wide Gamut
    };

//https://en.wikipedia.org/wiki/High-dynamic-range_video
// defined by the "Transfer characteristics" section of ISO/IEC 23001-8:2016 and H.273
    enum class Transfer : uint8_t {
        INVALID = 0,
        BT709 = 1, // ITU-R BT1361
        UNSPECIFIED = 2,
        RESERVED = 3,
        GAMMA22 = 4, // ITU-R BT470M / ITU-R BT1700 625 PAL & SECAM
        GAMMA28 = 5, //ITU-R BT470BG
        SMPTE170M = 6, // ITU-R BT601-6 525 or 625 / ITU-R BT1358 525 or 625 / ITU-R BT1700 NTSC
        SMPTE240M = 7,
        LINEAR = 8,
        LOG = 9, // Logarithmic transfer characteristic (100:1 range)
        LOG_SQRT = 10, // Logarithmic transfer characteristic (100 * Sqrt(10) : 1 range)
        IEC61966_2_4 = 11,
        BT1361_ECG = 12,
        sRGB = 13, // IEC 61966-2-1 (sRGB or sYCC)
        IEC61966_2_1 = sRGB,
        BT2020_10 = 14,
        BT2020_12 = 15,
        PQ = 16, // SMPTE ST 2084 for 10-, 12-, 14- and 16-bit systems
        SMPTEST2084 = PQ,
        XYZ = 17,
        SMPTEST428_1 = XYZ,
        // Not yet standardized
        HLG = 18,  // AKA BT.2100-2 hybrid-log gamma, HLG.
        ARIB_STD_B67 = HLG,
        scRGBLinear = 32,
        SceneReferredLinear = scRGBLinear,
        // TODO: black magic
        BFG = 64, // blackmagic film generation 5
    };

// defined by the "Matrix coefficients" section of ISO/IEC 23001-8:2016 and H.273
    enum class Matrix : uint8_t {
        RGB = 0, // order of coefficients is actually GBR, also IEC 61966-2-1 (sRGB)
        BT709 = 1, // ITU-R BT1361 / IEC 61966-2-4 xvYCC709 / SMPTE RP177 Annex B
        UNSPECIFIED = 2,
        RESERVED = 3,
        FCC = 4, // FCC Title 47 Code of Federal Regulations 73.682 (a)(20)
        BT601 = 5, // ITU-R BT601-6 625 / ITU-R BT1358 625 / ITU-R BT1700 625 PAL & SECAM / IEC 61966-2-4 xvYCC601
        BT470BG = BT601, // ITU-R BT.601 transfer matrix. Also used for SMPTE 170 and ITU-R BT.470-2 System B,G.
        SMPTE170M = 6, // ITU-R BT601-6 525 / ITU-R BT1358 525 / ITU-R BT1700 NTSC
        SMPTE240M = 7, // ST240. The conversion matrix for 1920 x 1135 HDTV images (following the SMPTE 240M 1995 standard).
        YCGCO = 8,
        BT2020_NCL = 9,
        BT2020_CL = 10,
        YDZDX = 11, // SMPTE 2085, Y'D'zD'x
        CHROMAT_NCL = 12,
        CHROMAT_CL = 13,
        ICTCP = 14,
        IPT_C2 = 15,   // SMPTE ST 2128, IPT-C2. dolby vision profile 5, 20
        YCGCO_RE =16, // YCgCo-R, even addition of bits(2), color depth = depth - 2
        YCGCO_RO =17, // YCgCo-R, odd addition of bits(1), color depth = depth - 1
    };

    enum class Range : uint8_t {
        INVALID,
        Limited,
        Narrow = Limited,
        Full,
        Wide,               // extended linear colorspace, e.g. scRGB. Apple also has wide range formats, e.g. 'tw22' is p216 with wide range
        Extended = Wide,
    };

  // Note, these are public variables.
    Primary primaries = Primary::INVALID;
    Transfer transfer = Transfer::INVALID;
    Matrix matrix = Matrix::UNSPECIFIED;
    Range range = Range::INVALID;

    constexpr bool isHDR10() const {
        return primaries == Primary::BT2100 && transfer == Transfer::PQ;
    }

    constexpr bool isHDR() const;

    constexpr bool isLinear() const { return transfer == Transfer::LINEAR || transfer == Transfer::scRGBLinear; }

    static constexpr bool isHDR(Transfer trc);

// for rgb data, full range. yuv data is limited range
    static constexpr ColorSpace sRGB() {
        return {ColorSpace::Primary::BT709, ColorSpace::Transfer::sRGB, ColorSpace::Matrix::BT709, ColorSpace::Range::Full};
    }

    constexpr void setIfUnspecified(const ColorSpace& cs);

    constexpr bool operator==(const ColorSpace& cs) const {
        return std::tie(primaries, transfer, matrix, range) == std::tie(cs.primaries, cs.transfer, cs.matrix, cs.range);// primaries == cs.primaries && transfer == cs.transfer && matrix == cs.matrix && range == cs.range;
    }

    constexpr bool operator!=(const ColorSpace& cs) const { return !this->operator==(cs); }
    // matrixToRgb(mat, outRange)

    constexpr explicit operator bool() const { // matrix can be UNSPECIFIED
        return primaries != Primary::INVALID && transfer != Transfer::INVALID && range != Range::INVALID;
    }
};

// TODO: inline static member vars?
inline constexpr ColorSpace ColorSpaceUnknown = {};
inline constexpr ColorSpace ColorSpaceBT709 = {ColorSpace::Primary::BT709, ColorSpace::Transfer::UNSPECIFIED/*BT709,1886*/, ColorSpace::Matrix::RGB, ColorSpace::Range::Full};
inline constexpr ColorSpace ColorSpaceBT601 = {ColorSpace::Primary::SMPTE170M, ColorSpace::Transfer::UNSPECIFIED/*BT709,1886*/, ColorSpace::Matrix::RGB, ColorSpace::Range::Full};
inline constexpr ColorSpace ColorSpaceBT2100_PQ = {ColorSpace::Primary::BT2020, ColorSpace::Transfer::PQ, ColorSpace::Matrix::RGB, ColorSpace::Range::Full};
inline constexpr ColorSpace ColorSpaceBT2100_HLG = {ColorSpace::Primary::BT2020, ColorSpace::Transfer::HLG, ColorSpace::Matrix::RGB, ColorSpace::Range::Full};
// linear, scene-referred luminance, d65 is 80nit. use with rgba16f
inline constexpr ColorSpace ColorSpaceSCRGB = {ColorSpace::Primary::BT709, ColorSpace::Transfer::scRGBLinear, ColorSpace::Matrix::RGB/**/, ColorSpace::Range::Wide};
// [0, 1] is sRGB. sRGBF?
inline constexpr ColorSpace ColorSpaceExtendedSRGB = {ColorSpace::Primary::BT709, ColorSpace::Transfer::sRGB, ColorSpace::Matrix::RGB/**/, ColorSpace::Range::Wide};
// linear, display-referred luminance
inline constexpr ColorSpace ColorSpaceExtendedLinearSRGB = {ColorSpace::Primary::BT709, ColorSpace::Transfer::LINEAR, ColorSpace::Matrix::RGB/**/, ColorSpace::Range::Wide};
inline constexpr ColorSpace ColorSpaceExtendedLinearDisplayP3 = {ColorSpace::Primary::P3_D65, ColorSpace::Transfer::LINEAR, ColorSpace::Matrix::RGB, ColorSpace::Range::Wide};
inline constexpr ColorSpace ColorSpaceExtendedDisplayP3 = {ColorSpace::Primary::P3_D65, ColorSpace::Transfer::sRGB, ColorSpace::Matrix::RGB, ColorSpace::Range::Wide};
inline constexpr ColorSpace ColorSpaceBT2100_G10 = {ColorSpace::Primary::BT2020, ColorSpace::Transfer::LINEAR, ColorSpace::Matrix::RGB, ColorSpace::Range::Wide};
inline constexpr ColorSpace ColorSpaceXYZ = {ColorSpace::Primary::XYZ, ColorSpace::Transfer::XYZ, ColorSpace::Matrix::BT709, ColorSpace::Range::Full};
inline constexpr ColorSpace ColorSpaceSRGB = {ColorSpace::Primary::BT709, ColorSpace::Transfer::sRGB, ColorSpace::Matrix::RGB, ColorSpace::Range::Full};

// CIE 1931 xy chromaticity coords of color primaries
struct Primaries {
    float R[2]{}; // aka. Rx, Ry. R[0] > 0 if valid
    float G[2]{};
    float B[2]{};
    float W[2]{}; // W[0] > 0 is valid, not limited to ST 2086

// is from a valid SEI message. see H265 D.3.28, ST 2086
    constexpr bool is2086() const {
        constexpr float x[] = {5.0f * 0.00002f, 37000.0f * 0.00002f}; // x range
        constexpr float y[] = {5.0f * 0.00002f, 42000.0f * 0.00002f};  // y range
        return R[0] >= x[0] && R[0] <= x[1] && R[1] >= y[0] && R[1] <= y[1]
            && G[0] >= x[0] && G[0] <= x[1] && G[1] >= y[0] && G[1] <= y[1]
            && B[0] >= x[0] && B[0] <= x[1] && B[1] >= y[0] && B[1] <= y[1]
            && W[0] >= x[0] && W[0] <= x[1] && W[1] >= y[0] && W[1] <= y[1]
            ;
    }

    constexpr bool operator==(const Primaries& p) const {
        return R[0] == p.R[0] && R[1] == p.R[1] && G[0] == p.G[0] && G[1] == p.G[1] && B[0] == p.B[0] && B[1] == p.B[1] && W[0] == p.W[0] && W[1] == p.W[1];
    }
    constexpr bool operator!=(const Primaries& that) const { return !(*this == that);}
};

// \sa chrome media hdr_metadata.h. android ColorSpace.Rgb
struct MasteringMetadata : Primaries {
    float luminance_max = 0;
    float luminance_min = 0;

// is from a valid SEI message. see H265 D.3.28, ST 2086
// av1: luminance_min can be 0
    constexpr bool isValidLuminance(bool st2086 = false) const {
        const float l[] = {st2086 ? 1.0f * 0.0001f : 0, 50000.0f * 0.0001f}; // min luminance range
        constexpr float L[] = {50000.0f * 0.0001f, 100000000.0f * 0.0001f}; // max luminance range
        return luminance_max > luminance_min    // 50000 is in both ranges, but can not be same
            && luminance_max >= L[0] && luminance_max <= L[1]
            && luminance_min >= l[0] && luminance_min <= l[1]
            ;
    }

    constexpr bool is2086() const {
        return isValidLuminance() && Primaries::is2086();
    };

    constexpr bool isValid(bool st2086 = false) const {
        return isValidLuminance(st2086) && is2086();
    }

    constexpr explicit operator bool() const { return isValid(); }
    // toSEI() const

    constexpr bool operator==(const MasteringMetadata& p) const {
        return this->Primaries::operator==(p) && luminance_max == p.luminance_max && luminance_min == p.luminance_min;
    }
    constexpr bool operator!=(const MasteringMetadata& that) const { return !(*this == that);}

    inline bool ensureValidOr(ColorSpace::Primary primaries = ColorSpace::Primary::P3_D65);

    [[nodiscard]] inline MasteringMetadata get_or(ColorSpace::Primary primaries = ColorSpace::Primary::P3_D65) const {
        MasteringMetadata m = *this;
        m.ensureValidOr(primaries);
        return m;
    }
};

struct ContentLightMetadata {
    unsigned MaxCLL = 0; // Max content light level (cd/m^2).
    unsigned MaxFALL = 0; // Max average light level per frame (cd/m^2).

    constexpr bool operator==(const ContentLightMetadata& that) const {
        return MaxCLL == that.MaxCLL && MaxFALL == that.MaxFALL;
    }
    constexpr bool operator!=(const ContentLightMetadata& that) const { return !(*this == that);}
};

struct HDRDynamicMetadata;

struct HDRMetadata {
    MasteringMetadata mastering;
    ContentLightMetadata content_light;
    const HDRDynamicMetadata* dynamic = nullptr; // memory managed by VideoFrame

    constexpr bool operator==(const HDRMetadata& that) const {
        return mastering == that.mastering && content_light == that.content_light;
    }
    constexpr bool operator!=(const HDRMetadata& that) const { return !(*this == that);}

    bool ensureValidOr(ColorSpace::Primary primaries = ColorSpace::Primary::P3_D65) {
        return mastering.ensureValidOr(primaries);
    }

    [[nodiscard]] HDRMetadata get_or(ColorSpace::Primary primaries = ColorSpace::Primary::P3_D65) const {
        HDRMetadata m = *this;
        m.ensureValidOr(primaries);
        return m;
    }
};

struct ColorDisplayDesc : public ColorSpace, HDRMetadata {};

MDK_API const char* const to_string(ColorSpace::Primary p);
MDK_API const char* const to_string(ColorSpace::Transfer t);
MDK_API const char* const to_string(ColorSpace::Matrix m);
MDK_API const char* const to_string(ColorSpace::Range r);
MDK_API void from_string(ColorSpace* cs, const char* prim = nullptr, const char* trc = nullptr, const char* m = nullptr, const char* range = nullptr);
/*
 m: 3x3
*/
MDK_API const Primaries& GetPrimariesData(ColorSpace::Primary p);
MDK_API void MatrixLinearRGB2XYZ(float* m, const Primaries& p, bool rowMajor = false);
static inline void MatrixLinearRGB2XYZ(float* m, ColorSpace::Primary p, bool rowMajor = false) {
    MatrixLinearRGB2XYZ(m, GetPrimariesData(p), rowMajor);
}
MDK_API void MatrixXYZ2LinearRGB(float* m, const Primaries& p, bool rowMajor = false);
static inline void MatrixXYZ2LinearRGB(float* m, ColorSpace::Primary p, bool rowMajor = false) {
    MatrixXYZ2LinearRGB(m, GetPrimariesData(p), rowMajor);
}
MDK_API void MatrixLinearRGB2RGB(float* m, const Primaries& Pin, const Primaries& Pout, bool rowMajor = false);
static inline void MatrixLinearRGB2RGB(float* m, ColorSpace::Primary Pin, ColorSpace::Primary Pout, bool rowMajor = false) {
    if (Pin != Pout)
        MatrixLinearRGB2RGB(m, GetPrimariesData(Pin), GetPrimariesData(Pout), rowMajor);
}

// out rgb is in full range
// rowMajor: true for d3d, false for gl
// out matrix is 4x4. YCC(YCbCr, YCgCo) to rgb
// TODO: all combination of in/out color model, ColorSpace, depth
MDK_API void MatrixToRGB(float* out, int depth = 8, ColorSpace::Matrix inM = ColorSpace::Matrix::BT709, ColorSpace::Range inR = ColorSpace::Range::Limited, ColorSpace::Range outR = ColorSpace::Range::Full, bool rowMajor = false);
// depth: yuv depth
MDK_API void MatrixFromRGB(float* out, int depth = 8, ColorSpace::Matrix outM = ColorSpace::Matrix::BT709, ColorSpace::Range outR = ColorSpace::Range::Limited, ColorSpace::Range inR = ColorSpace::Range::Full, bool rowMajor = false);

/*!
 * Transfer ↔ relative linear light. PQ/HLG results are scaled by NominalSignalPeak
 * (relative to kRefWhite / kRefWhiteHLG), not absolute nits. Unsupported transfers
 * fall back to sRGB.
 */
MDK_API float ToLinear(float encoded, ColorSpace::Transfer trc);
MDK_API float FromLinear(float linear, ColorSpace::Transfer trc);

constexpr float kRefWhite = 203.0f; // The value of 100 cd/m² comes from ITU-R documents such as ITU-R BT.2100. value 203.0 is from BT.2408
constexpr float kRefWhiteHLG = 3.17955f; // cited HLG 75% level(transferred to scene space)

// ST.2084 PQ constants (ITU-R BT.2100 / SMPTE ST 2084).
constexpr float PQ_M1 = 2610.f / (4096.f * 4.f); // 0.1593017578125
constexpr float PQ_M2 = 2523.f / 4096.f * 128.f; // 78.84375
constexpr float PQ_C1 = 3424.f / 4096.f;         // 0.8359375
constexpr float PQ_C2 = 2413.f / 4096.f * 32.f;  // 18.8515625
constexpr float PQ_C3 = 2392.f / 4096.f * 32.f;  // 18.6875

// BT.2100 HLG OETF constants.
constexpr float HLG_A = 0.17883277f;
constexpr float HLG_B = 1.0f - 4.0f * HLG_A; // 0.28466892
constexpr float HLG_C = 0.55991073f;         // 0.5 - a*ln(4a)

constexpr float NominalSignalPeak(ColorSpace::Transfer trc)
{
    switch (trc) {
    case ColorSpace::Transfer::PQ: return 10000.0f/kRefWhite;
    case ColorSpace::Transfer::HLG: return 12.0f / kRefWhiteHLG;
    //vlog: 46.0855;
    //slog1: 6.52;
    //slog2: 9.212;
    default: break;
    }
    return 1.0f;
}

static constexpr float SignalPeak(ColorSpace::Transfer trc, float luminance_max, unsigned MaxCLL)
{
    const float peak = NominalSignalPeak(trc);
    if (peak <= 1.0f) // not hdr, but metadata is left after converting from hdr
        return peak;
    if (MaxCLL > 0) {
        const auto p = (float)MaxCLL/kRefWhite;
        if (p <= 1.0f)
            return peak;
        return p;
    }
    if (luminance_max > 0) { // Xperia_HLG.mp4
        const auto p =luminance_max/kRefWhite;
        if (p <= 1.0f)
            return peak;
        return p;
    }
    return peak;
}

static constexpr bool IsWideGamut(ColorSpace::Primary p) {
    switch (p) {
    case ColorSpace::Primary::BT2020:
    case ColorSpace::Primary::DCI_P3:
    case ColorSpace::Primary::P3_D65:
    case ColorSpace::Primary::FILM:
    case ColorSpace::Primary::XYZ:
        return true;
    default:
        return false;
    }
}

constexpr void ColorSpace::setIfUnspecified(const ColorSpace& cs) {
    switch (primaries) {
    case Primary::UNSPECIFIED:
    case Primary::INVALID:
    case Primary::RESERVED:
        primaries = cs.primaries;
        break;
    default:
        break;
    }
    switch (transfer) {
    case Transfer::UNSPECIFIED:
    case Transfer::INVALID:
    case Transfer::RESERVED:
        transfer = cs.transfer;
        break;
    default:
        break;
    }
    switch (matrix) {
    case Matrix::UNSPECIFIED:
    case Matrix::RESERVED:
        matrix = cs.matrix;
        break;
    default:
        break;
    }
    if (range == Range::INVALID)
        range = cs.range;
    if (isHDR(cs.transfer) && !isHDR(transfer)
        && std::to_underlying(matrix) >= std::to_underlying(Matrix::BT2020_NCL)
        && matrix == cs.matrix) {
        transfer = cs.transfer;
        if (!IsWideGamut(primaries))
            primaries = cs.primaries;
    }
}

constexpr bool ColorSpace::isHDR(Transfer trc)
{
    return NominalSignalPeak(trc) > 1.0f;
}

constexpr bool ColorSpace::isHDR() const
{
    return NominalSignalPeak(transfer) > 1.0f
        || range == ColorSpace::Range::Wide;
}


bool MasteringMetadata::ensureValidOr(ColorSpace::Primary primaries)
{
    bool valid = Primaries::is2086();
    if (!valid) {
        (Primaries&)*this = GetPrimariesData(primaries);
    }
    if (!isValidLuminance()) {
        valid = false;
        luminance_min = 0.005f;
        luminance_max = 1000.0f;
    }
    return valid;
}

typedef struct DolbyVisionConfig { // ConfigurationRecord
// TODO: same struct as dvcC using bit fields?
    uint8_t major = 0;
    uint8_t minor = 0;
    uint8_t profile = 0;
    uint8_t level = 0;
    // rpu, el, bl: bool
    uint8_t rpu = 0;
    uint8_t el = 0;
    uint8_t bl = 0;
    uint8_t bl_signal_compatibility_id = 0;
} DolbyVisionConfig;

// internal use
std::string to_string(const HDRMetadata& hmd);


enum class ToneMap : uint8_t {
    No, // None defined in X11/X.h
    BT2390,
    Hable,
    ACES,
    // TODO: SPline, libplacebo
    Count,
};

MDK_NS_END