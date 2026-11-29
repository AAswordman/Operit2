/*
 * Copyright (c) 2012-2026 WangBin <wbsecg1 at gmail.com>
 * AI participated
 * Original code is from QtAV project
 */
#pragma once
#include "global.h"
#include <bit>

MDK_NS_BEGIN
/*!
 * \brief The PixelFormat enum
 * In the real world a layout usually has a corresponding color space, a layout without color is meaningles, then it becomes pixel format. It's what I understand.
 */
enum class PixelFormat {
    Unknown = -1,
    // single-channel formats
    // 1 channel formats
    MONO_WHITE, // TODO: WHITE
    MONO_BLACK, // BLACK
    PAL8,
    GRAY,
    L008 = GRAY, // YUV400
    GRAY9LE,
    GRAY9BE,
    GRAY10LE,
    GRAY10BE,
    L010LE, // 10 bit little-endian one component, stored as 10 MSBs of 16 bits, lower 6bits 0
    L010BE,
    GRAY12LE,
    GRAY12BE,
    L012LE, // 12 bit little-endian one component, stored as 12 MSBs of 16 bits, lower 4bits 0
    L012BE,
    GRAY14LE,
    GRAY14BE,
    GRAY16LE,
    L016 = GRAY16LE, // 16 bit little-endian one component
    GRAY16BE,
    GRAY32LE,
    GRAY32BE,
    GRAYF16LE,
    GRAYF16BE,
    GRAYF32LE,
    GRAYF32BE,

    // BCn not supported on ios?
    BC4, // grayscale
    ATI1 = BC4,

    // 2 channels
    YA8,
    YA16LE,
    YA16BE,
    YAF16LE,
    YAF16BE,
    YAF32LE,
    YAF32BE,

    // packed yuv
    VYU444, // packed VYU 4:4:4, 24bpp. kCVPixelFormatType_444YpCbCr10
    V308 = VYU444,
    // DXGI_FORMAT_V208: 8 bit YCbCrA 4:4. DXGI_FORMAT_V408 8 bit YCbCrA 4:4:4:4
    UYVY422,
    VYUY422, // for uyvy422 gpu format(bgrg). GL_APPLE_rgb_422: YUV map to GBR
    YUYV422,
    YUY2 = YUYV422,
    YVYU422, // no AVPixelFormat
    UYVA422, // uyvy422 CVPixelBuffer mapped as gl/metal bgrg 422 texture is actually vyua if no copy
    VYUA422, // uyvy422 CVPixelBuffer mapped as gl/metal bgrg 422 texture is actually vyua if no copy
    //UYYVYY411
    AYUV, // 'y408', kCVPixelFormatType_4444AYpCbCr8,
    Y408 = AYUV,
    XYUV,
    UYVA, // 4444YpCbCrA8
    V408 = UYVA,
    // DXGI_FORMAT_AYUV, VK_FORMAT_B8G8R8A8_UNORM
    VUYA, // packed 444. MS foucc 'AYUV'
    VUYX, // packed 444, no alpha

    // 10bit packed yuv
    // https://wiki.multimedia.cx/?title=V210
    // http://www.bitjazz.com/en/products/sheervideo/faq/formats/pixel_formats.php
    //V210, // uyv422, 10bit, le. kCVPixelFormatType_422YpCbCr10, MS fourcc V210

    Y210LE, // yuyv422, 10bits per channel, 20bpp, data in high bits. DXGI_FORMAT_Y210. VK_FORMAT_G10X6B10X6G10X6R10X6_422_UNORM_4PACK16?
    Y210BE,

    Y212LE,
    Y212BE,

// FIXME: y410 = u10y10v10a2
    Y410, // AVYU 32bpp(A=2), 10bit, le. (msb)2A 10V 10Y 10U(lsb). DXGI_FORMAT_Y410, VK_FORMAT_A2B10G10R10_UNORM_PACK32
    XV30LE, // (msb)2X 10V 10Y 10U(lsb)
    XV30BE, // (msb)2X 10V 10Y 10U(lsb)
    V30XLE, // packed VYUX 4:4:4 like XV30, 32bpp, (msb)10V 10Y 10U 2X(lsb). kCVPixelFormatType_444YpCbCr10
    V410 = V30XLE,
    V30XBE,
    // 16bit packed yuv
    Y412, // (msb)12A4 12V4 12Y4 12U4(lsb)
    XV36LE, // Y412 with undefined alpha
    XV36BE, // Y412 with undefined alpha

    //V216, // uyv422, 16bit, 64bpp le. for 10, 12, 14, 16bit uyv422. kCVPixelFormatType_422YpCbCr16, MS fourcc V216. u16y16v16x16u16
    Y216LE, // YUYV422 (msb) Cr0:Y1:Cb0:Y0 16:16:16:16 (lsb). DXGI_FORMAT_Y216, VK_FORMAT_G16B16G16R16_422_UNORM
    Y216BE,
// FIXME: y410 = u16y16v16a16
    Y416, // (msb) AVYU (lsb) 64bpp(A=16), 16bit, le. DRM_FORMAT_Y416, DXGI_FORMAT_Y416, VK_FORMAT_R16G16B16A16_UNORM
    XV48LE, // Y416 alpha undefined
    XV48BE,
    AYUV64LE,
    //Y416 = AYUV64LE,
    AYUV64BE,

    // 8bit planar yuv, 2, 3, 4 planes
    NV12, // 8bit 420. 420v/420f
    NV21,
    NV16, // 8bit 422. 422v/422f, P208, DXGI_FORMAT_P208, VK_FORMAT_G8_B8R8_2PLANE_422_UNORM
    NV24, // 8bit 444, 24bpp. 444v/444f
    NV42,
    YUV410P,
    YUV411P,
    YUV420P,
    YV12, //TODO yv16 (vaapi)
    YUV422P,
    YUV440P,
    YUV444P,
    NV12A, // NV12 + 8bit full range alpha plane,
    V0A8 = NV12A,
    YUVA420P,
    YUVA422P,
    YUVA444P,

    // 9bit planar yuv
    YUV420P9LE,
    YUV420P9BE,
    YUV422P9LE,
    YUV422P9BE,
    YUV444P9LE,
    YUV444P9BE,
    YUVA420P9LE,
    YUVA420P9BE,
    YUVA422P9LE,
    YUVA422P9BE,
    YUVA444P9LE,
    YUVA444P9BE,

    // 10bit yuv
    P010LE, // NV12 10bit MSB, lower 6bits 0
    X420 = P010LE, // 10(X)bit 420
    P010BE,
    NV20LE, // NV20LE, NV16 10bit MSB, 422
    NV20BE,
    P210LE, // NV20LE, NV16 10bit MSB, 422, lower 6bits 0. VK_FORMAT_G10X6_B10X6R10X6_2PLANE_422_UNORM_3PACK16
    X422 = P210LE, // 10(X)bit 422. X=10
    P210BE, // NV20BE

    P410LE, // 10(X)bit 444 NV24 MSB, NV30LE?
    X444 = P410LE, // 10(X)bit 444
    P410BE,

    N010, // like P010, but no padding data. used by rockchip
    N210,

    YUV420P10LE,
    YUV420P10BE,
    YUV422P10LE,
    YUV422P10BE,
    YUV440P10LE,
    YUV440P10BE,
    YUV444P10LE,
    YUV444P10BE,
    YUV444P10MSBLE,
    YUV444P10MSBBE,
    YUVA420P10LE,
    YUVA420P10BE,
    YUVA422P10LE,
    YUVA422P10BE,
    YUVA444P10LE,
    YUVA444P10BE,
    // 12bit yuv
    P012LE,
    TF20 = P012LE, // apple tv20, tf20, tw20
    P012BE,
    P212LE,
    TF22 = P212LE, // apple tv22, tf22, tw22
    P212BE,
    P412LE,
    TF44 = P412LE, // apple tv44, tf44, tw44
    P412BE,
    YUV420P12LE,
    YUV420P12BE,
    YUV422P12LE,
    YUV422P12BE,
    YUV440P12LE,
    YUV440P12BE,
    YUV444P12LE,
    YUV444P12BE,
    YUV444P12MSBLE,
    YUV444P12MSBBE,
    YUVA422P12LE,
    YUVA422P12BE,
    YUVA444P12LE,
    YUVA444P12BE,
    // 14bit yuv
    YUV420P14LE,
    YUV420P14BE,
    YUV422P14LE,
    YUV422P14BE,
    YUV444P14LE,
    YUV444P14BE,
    // 16bit yuv
    P016LE, // NV12 16bit
    SV20 = P016LE, // used by 10~16bit bi-planar 420 video(limited) range formats
    P016BE,
    P216LE, // NV16 16bit. NV32? 32bpp. VK_FORMAT_G16_B16R16_2PLANE_422_UNORM
    SV22 = P216LE, // kCVPixelFormatType_422YpCbCr16BiPlanarVideoRange. used by 10~16bit bi-planar 422 video(limited) range formats
    P216BE,
    P416LE, // 16(X)bit 444 NV24 MSB, NV48LE? 48bpp
    SV44 = P416LE, // kCVPixelFormatType_444YpCbCr16BiPlanarVideoRange 'sv44'. used by 10~16bit bi-planar 444 video(limited) range formats
    P416BE,
    P416ALE, // P416LE + 16bit full range alpha plane
    S4AS = P416ALE,
    P416ABE,

    //Q416,           // yuv444p 16bit MSB. same as YUV444P16LE? https://github.com/intel/libva/pull/735

    YUV420P16LE,
    YUV420P16BE,
    YUV422P16LE,
    YUV422P16BE,
    YUV444P16LE,
    YUV444P16BE,
    YUVA420P16LE,
    YUVA420P16BE,
    YUVA422P16LE,
    YUVA422P16BE,
    YUVA444P16LE,
    YUVA444P16BE,

    // packed rgb
    RGB4, // bitstream, 4bpp, (msb)1R 2G 1B(lsb)
    BGR4, // bitstream,  4bpp, (msb)1B 2G 1R(lsb)
    RGB4_BYTE,
    BGR4_BYTE, // 8bpp, (msb)1R 2G 1B(lsb)
    RGB8, // (msb)2R 3G 3B(lsb)
    BGR8, // (msb)2B 3G 3R(lsb)
    RGB24,
    BGR24,
    ARGB,
    RGBA,
    ABGR,
    BGRA,
    // XRGB, RGBX, XBGR, BGRX data layout are the same as ARGB, RGBA, ABGR, BGRA, except X is not alpha and not used. channels() == 3
    XRGB,
    RGBX,
    XBGR,
    BGRX,
    // 10bit
    X2RGB10LE,          // packed RGB 10:10:10, 30bpp, (msb)2X 10R 10G 10B(lsb), little-endian, X=unused/undefined
    X2RGB10BE,
    X2BGR10LE,
    X2BGR10BE,
    //16bit
    RGB48LE,
    RGB48BE,
    BGR48LE,
    BGR48BE,
    RGBA64LE,
    RGBA64BE,
    BGRA64LE,
    BGRA64BE,
    // planar rgb
    GBRP,
    GBRAP,
    GBRP9LE,
    GBRP9BE,
    GBRP10LE,
    GBRP10BE,
    GBRP10MSBLE,
    GBRP10MSBBE,
    GBRAP10LE,
    GBRAP10BE,
    GBRP12LE,
    GBRP12BE,
    GBRP12MSBLE,
    GBRP12MSBBE,
    GBRAP12LE,
    GBRAP12BE,
    GBRP14LE,
    GBRP14BE,
    GBRAP14LE,
    GBRAP14BE,
    RGBP16LE,
    RGBP16BE,
    GBRP16LE,
    GBRP16BE,
    GBRAP16LE,
    GBRAP16BE,
    GBRAP32LE,
    GBRAP32BE,
    // floating point
    GBRPF16LE,
    GBRPF16BE,
    GBRAPF16LE,
    GBRAPF16BE,
    RGBPF32LE,
    RGBPF32BE,
    GBRPF32LE,
    GBRPF32BE,
    GBRAPF32LE,
    GBRAPF32BE,
    //
    RGB565LE,
    RGB565BE,
    BGR565LE,
    BGR565BE,
    RGB555LE,
    RGB555BE,
    BGR555LE,
    BGR555BE,
    RGB444LE,
    RGB444BE,
    BGR444LE,
    BGR444BE,

    XYZ12LE,
    XYZ12BE,
    XYZP12LE,
    XYZP12BE,
    XYZP12MSBLE,
    XYZP12MSBBE,

    GBR420SP,
    GBR444SP,
    GBR420SP10LE,
    GBR444SP10LE,

    RGBF16LE,
    RGBF16BE,
    RGBAF16LE,
    RGhA = RGBAF16LE,
    RGBAF16BE,

    RGBF32LE,
    RGBF32BE,

    RGBAF32LE, // RGfA, kCVPixelFormatType_128RGBAFloat
    RGBAF32BE,
    BGRAF32LE,
    BGRAF32BE,

    RGB96LE, // packed RGBA 32:32:32, 96bpp, RGBRGB...
    RGB96BE,
    RGBA128LE,
    RGBA128BE,

    // TODO: bi-planar rgb-a, from HapM, 1 rgb plane, 1 alpha plane, same plane width/height

    // 3/4 channels 1 plane compressed formats
    BC1,
    DXT1 = BC1,
    BC2,
    DXT2 = BC2,
    DXT3 = BC2,
    BC3,
    DXT4 = BC3,
    DXT5 = BC3,
    BC3CoCgSY, // BC3 compressed, in YCgCo colorspace, with channel reordering and CgCo scaled, 4444 channels [Co, Cg, Scale, Y]
    BC34CoCgSY, // HapM, 2 planes: BC3 + BC4 => CoCgSY + A

    //BC5, // 2 × grayscale
    //ATI2 = BC5,
    //BC6H, // bc6 hfloat
    //BC7,

    // hap BC6S, BC6U for hdr

    Bayer_BGGR8,
    Bayer_RGGB8,
    Bayer_GBRG8,
    Bayer_GRBG8,

    Bayer_BGGR16LE,
    Bayer_BGGR16BE,
    Bayer_RGGB16LE,
    Bayer_RGGB16BE,
    Bayer_GBRG16LE,
    Bayer_GBRG16BE,
    Bayer_GRBG16LE,
    Bayer_GRBG16BE,

// Tiled formats, bit range: [16, 18] [19, 21], tile size range: 2^[0, 7] x 2^[0, 7], tile size = 2^((F >> 16) & 0x7) x 2^((F >> 19) & 0x7)
    //NV12T32x32 = NV12|(5<<16)|(5<<19), // NV12 tiled format, tile size 32x32
    //NV12T64x32 = NV12|(6<<16)|(5<<19), // NV12 tiled format, tile size 64x32

    Count,

    // add alias at last
#undef PIXFMT_NE
#define PIXFMT_NE(X) X = std::endian::native == std::endian::big ? X##BE : X##LE
    PIXFMT_NE(GRAY9),
    PIXFMT_NE(GRAY10),
    PIXFMT_NE(L010),
    PIXFMT_NE(GRAY12),
    PIXFMT_NE(L012),
    PIXFMT_NE(GRAY14),
    PIXFMT_NE(GRAY16),
    PIXFMT_NE(GRAY32),
    PIXFMT_NE(GRAYF16),
    PIXFMT_NE(GRAYF32),
    PIXFMT_NE(YA16),
    PIXFMT_NE(YAF16),
    PIXFMT_NE(YAF32),
    PIXFMT_NE(Y210),
    PIXFMT_NE(Y212),
    PIXFMT_NE(Y216),
    PIXFMT_NE(XV30),
    PIXFMT_NE(V30X),
    PIXFMT_NE(XV36),
    PIXFMT_NE(XV48),
    PIXFMT_NE(AYUV64),
    PIXFMT_NE(YUV420P9),
    PIXFMT_NE(YUV422P9),
    PIXFMT_NE(YUV444P9),
    PIXFMT_NE(YUVA420P9),
    PIXFMT_NE(YUVA422P9),
    PIXFMT_NE(YUVA444P9),
    PIXFMT_NE(P010),
    PIXFMT_NE(NV20),
    PIXFMT_NE(P210),
    PIXFMT_NE(P410),
    PIXFMT_NE(YUV420P10),
    PIXFMT_NE(YUV422P10),
    PIXFMT_NE(YUV444P10),
    PIXFMT_NE(YUV444P10MSB),
    PIXFMT_NE(YUVA420P10),
    PIXFMT_NE(YUVA422P10),
    PIXFMT_NE(YUVA444P10),
    PIXFMT_NE(P012),
    PIXFMT_NE(P212),
    PIXFMT_NE(P412),
    PIXFMT_NE(YUV420P12),
    PIXFMT_NE(YUV422P12),
    PIXFMT_NE(YUV444P12),
    PIXFMT_NE(YUV444P12MSB),
    PIXFMT_NE(YUVA422P12),
    PIXFMT_NE(YUVA444P12),
    PIXFMT_NE(YUV420P14),
    PIXFMT_NE(YUV422P14),
    PIXFMT_NE(YUV444P14),
    PIXFMT_NE(P016),
    PIXFMT_NE(P216),
    PIXFMT_NE(P416),
    PIXFMT_NE(P416A),
    PIXFMT_NE(YUV420P16),
    PIXFMT_NE(YUV422P16),
    PIXFMT_NE(YUV444P16),
    PIXFMT_NE(YUVA420P16),
    PIXFMT_NE(YUVA422P16),
    PIXFMT_NE(YUVA444P16),
    PIXFMT_NE(X2RGB10),
    PIXFMT_NE(X2BGR10),
    PIXFMT_NE(RGB48),
    PIXFMT_NE(BGR48),
    PIXFMT_NE(RGBA64),
    PIXFMT_NE(BGRA64),
    PIXFMT_NE(GBRP9),
    PIXFMT_NE(GBRP10),
    PIXFMT_NE(GBRP10MSB),
    PIXFMT_NE(GBRAP10),
    PIXFMT_NE(GBRP12),
    PIXFMT_NE(GBRP12MSB),
    PIXFMT_NE(GBRAP12),
    PIXFMT_NE(GBRP14),
    PIXFMT_NE(GBRAP14),
    PIXFMT_NE(RGBP16),
    PIXFMT_NE(GBRP16),
    PIXFMT_NE(GBRAP16),
    PIXFMT_NE(GBRAP32),
    PIXFMT_NE(GBRPF16),
    PIXFMT_NE(GBRAPF16),
    PIXFMT_NE(RGBPF32),
    PIXFMT_NE(GBRPF32),
    PIXFMT_NE(GBRAPF32),
    PIXFMT_NE(RGB565),
    PIXFMT_NE(BGR565),
    PIXFMT_NE(RGB555),
    PIXFMT_NE(BGR555),
    PIXFMT_NE(RGB444),
    PIXFMT_NE(BGR444),
    PIXFMT_NE(XYZ12),
    PIXFMT_NE(XYZP12),
    PIXFMT_NE(XYZP12MSB),
    PIXFMT_NE(RGBF16),
    PIXFMT_NE(RGBAF16),
    PIXFMT_NE(RGBF32),
    PIXFMT_NE(RGBAF32),
    PIXFMT_NE(BGRAF32),
    PIXFMT_NE(Bayer_BGGR16),
    PIXFMT_NE(Bayer_RGGB16),
    PIXFMT_NE(Bayer_GBRG16),
    PIXFMT_NE(Bayer_GRBG16),
};

/*!
 * \brief The VideoFormat class
 * Describe pixel data layout
 */
class MDK_API VideoFormat
{
public:
    static PixelFormat fromName(const char* name);
    static struct PixelLayout const* next(struct PixelLayout const* layout = nullptr);
    constexpr VideoFormat() = default;
    constexpr VideoFormat(PixelFormat fmt) : fmt_(fmt) {}
    VideoFormat(struct PixelLayout const* layout);
    // TODO: move
    constexpr VideoFormat& operator=(PixelFormat pixfmt) { fmt_ = pixfmt; return *this; }
    VideoFormat& operator=(struct PixelLayout const* layout);
    constexpr bool operator==(const VideoFormat& fmt) const { return format() == fmt.format();}  // some formats like bayer rgb have the same layout
    constexpr bool operator==(PixelFormat fmt) const { return format() == fmt;}
    constexpr bool operator!=(const VideoFormat& fmt) const { return !this->operator==(fmt);}
    constexpr bool operator!=(PixelFormat fmt) const { return !this->operator==(fmt);}
    constexpr PixelFormat format() const { return fmt_; }
    struct PixelLayout const* layout() const;
    const char* name() const;
    constexpr bool isValid() const { return fmt_ != PixelFormat::Unknown; }
    constexpr explicit operator bool() const { return isValid(); }
    constexpr operator PixelFormat() const {return format();}
    bool compareChannel(int c, int plane, int step, int offset, int shift, int depth) const;
    // number of LSB to shift away to get the value
    int channelShift(int c = 0) const;
    /*!
     * \brief channels
     * \return number of channels(components) the the format. e.g. RGBA has 4 channels, NV12 is 3
     */
    int channels() const;
    /*!
     * \brief channels
     * \return number of channels in a plane
     */
    int channels(int plane) const;
    /*!
     * \brief planeCount
     * \return 0 if not a valid format
     */
    int planeCount() const;
    /*!
     * https://wiki.videolan.org/YUV
     * bytesPerPixel()
     *  YUV420P: 1pix = 4Y+U+V, (4*8+8+8)/4 = 12
     * bytesPerPixel(plane) is different, for example
     * uyvy422 bytesPerPixel(0) = 8+8+8 = 24, while bytesPerPixel() = (2*8+8+8)/2 = 16
     * NOTE: compressed formats returns uncompressed value because some formats(ASTC_mxn) bpp is not an int. use bytesPerFrame instead
     */
    int bitsPerPixel() const;
    /// nv12: 16 for uv plane
    // NOTE: compressed formats returns uncompressed value because some formats(ASTC_mxn) bpp is not an int. use bytesPerFrame instead
    int bitsPerPixel(int plane) const;
    /// bgr24 is 24 not 32
    int bitsPerPixelPadded() const;
    int bytesPerPixel() const { return (bitsPerPixel() + 7) >> 3; }
    int bytesPerPixel(int plane) const { return (bitsPerPixel(plane) + 7) >> 3; }
    /*!
     * \brief bitsPerChannel
     * \return number of bits per channel (0 if uneven)
     */
    int bitsPerChannel() const;
/*!
  \brief bytesPerLine
  \param width width in pixels
  \return line size for given width at plane. If format is compressed, it's the bytes of one row of blocks.
 */
    int bytesPerLine(int width, int plane) const;

    // return the frame bytes for given size in pixels
    // Compressed planes include all block rows, rounding partial blocks up.
    int bytesForPlane(int w, int h, int plane) const;
    // return the frame bytes for given size in pixels
    int bytesPerFrame(int w, int h) const;
    /*!
     * \brief subsampleWidth
     * \param lumaWidth
     * \return U, V component (or channel) width for the given luma width.
     */
    int subsampleWidth(int lumaWidth) const;
    int subsampleHeight(int lumaHeight) const;
    /*!
     * \brief width
     * plane width for given lumaWidth in current format
     * \return w if plane <= 0 or plane > 2(alpha plane). otherwise subsampleWidth
     */
    int width(int w, int plane) const { return plane <= 0 || (hasAlpha() && plane == planeCount() - 1) ? w : subsampleWidth(w); }
    int height(int h, int plane) const { return plane <= 0 || (hasAlpha() && plane == planeCount() - 1) ? h : subsampleHeight(h); }
    /*!
     * \brief normalizedWidth
     * \return 1.0 for plane <= 0. otherwise chroma width
     */
    float normalizedWidth(int plane) const;
    float normalizedHeight(int plane) const;
    bool isBigEndian() const;
    bool hasPalette() const;
    //bool isPseudoPaletted() const;
    /**
     * All values of a component are bit-wise packed end to end.
     */
    bool isBitStream() const;
/*!
  floating point values, 16, 32, 64 bits
 */
    bool isFloat() const;
    /*!
     * \brief isPlanar
     * \return true if is planar or semi planar
     * Semi-planar: 2 planes instead of 3, one plane for luminance, and one plane for both chrominance components.
     * They are also sometimes referred to as biplanar formats also
     * Packed: 1 plane
     * Planar: 1 plane for each channel
     */
    bool isPlanar() const { return planeCount() > 1; }
/*!
  \brief isSemiPlanar
  1 plane as 2 channels, for example NV12, P010, NV12A and P416A
 */
 // TODO: use flags RGB|Compressed|... to reduce apis
    bool isSemiPlanar() const { return channels() > 2 && channels() - planeCount() == 1; }
    bool isRGB() const;
    bool isXYZ() const;
    bool isYUV() const { return channels() >= 3 && !isRGB() && !isXYZ(); }
    bool isCompressed() const;
    bool hasAlpha() const;
    bool isBayer() const;
// TODO: modifiers instead of tileSize?
    constexpr int tileWidth() const { return 1 << ((std::to_underlying(fmt_) >> 16) & 0x7); }
    constexpr int tileHeight() const { return 1 << ((std::to_underlying(fmt_) >> 19) & 0x7); }
/*!
  \brief channelMap
  channel order array of size 4. for example, rgba is [0, 1, 2, 3], bgra is [2, 1, 0, 3], nv12 is [0, 1, 2, 0], gray is [0, 0, 0, 0].
  rgb with unknown alpha channel(e.g. bgr0, xbgr) will ignore alpha
 */
    const uint8_t* channelMap() const;
    void channelMap4x4(float* m) const;

    VideoFormat addAlphaPlane() const;
/*!
  \brief channelFormat
  format at channel. PixelFormat::Unknown if not found, or not a single-channel format
  Matches sample storage independently of RGB/XYZ semantics for uncompressed formats.
*/
    PixelFormat channelFormat(int channel) const;
/*!
  \brief planeFormat
  format of a plane as a standalone single-plane format. PixelFormat::Unknown if not found.
  Uncompressed planes match sample storage independently of RGB/XYZ semantics.
  e.g. GBRP or YUV420P plane 0/1/2 => GRAY, NV12 plane 1 => YA8, BC34CoCgSY plane 0/1 => BC3CoCgSY/BC4
*/
    PixelFormat planeFormat(int plane) const;
    bool toGL(int* internalFormat, unsigned int* dataFormat, unsigned int* dataType, bool rg = true, float* channelMap4x4 = nullptr) const;
private:
    PixelFormat fmt_ = PixelFormat::Unknown;
};

inline constexpr bool operator==(PixelFormat pixfmt, const VideoFormat& fmt) noexcept
{
    return fmt == pixfmt;
}

MDK_NS_END
// in namespace?
MDK_API std::ostream & operator<< (std::ostream &out, const MDK_NS_PREPEND(VideoFormat)& format);
MDK_API std::ostream & operator<< (std::ostream &out, MDK_NS_PREPEND(PixelFormat) format);
