/*
 * Copyright (c) 2016-2026 WangBin <wbsecg1 at gmail.com>
 * AI participated
 */
#pragma once
#ifndef MEDIAINFO_NO_AUDIO
#include "AudioFormat.h"
#endif //MEDIAINFO_NO_AUDIO
#include "Buffer.h"
#include "ColorSpace.h"
#include "global.h"
#include <string>
#include <unordered_map>
#include <vector>

MDK_NS_BEGIN

// matches AV_PROFILE_* in libavcodec/defs.h
enum class CodecProfile : int {
    Unknown = -99,
    Reserved = -100,

    AAC_Main = 0,
    AAC_Low = 1,
    AAC_SSR = 2,
    AAC_LTP = 3,
    AAC_HE = 4,
    AAC_HE_V2 = 28,
    AAC_LD = 22,
    AAC_ELD = 38,
    AAC_USAC = 41,
    MPEG2_AAC_Low = 128,
    MPEG2_AAC_HE = 131,

    DNXHD = 0,
    DNXHR_LB = 1,
    DNXHR_SQ = 2,
    DNXHR_HQ = 3,
    DNXHR_HQX = 4,
    DNXHR_444 = 5,

    DTS = 20,
    DTS_ES = 30,
    DTS_96_24 = 40,
    DTS_HD_HRA = 50,
    DTS_HD_MA = 60,
    DTS_Express = 70,
    DTS_HD_MA_X = 61,
    DTS_HD_MA_X_IMAX = 62,

    EAC3_DDP_Atmos = 30,

    TrueHD_Atmos = 30,

    MPEG2_422 = 0,
    MPEG2_High = 1,
    MPEG2_SS = 2,
    MPEG2_SNR_Scalable = 3,
    MPEG2_Main = 4,
    MPEG2_Simple = 5,

    H264_Constrained = (1 << 9),  // constraint_set1_flag
    H264_Intra = (1 << 11),       // constraint_set3_flag

    H264_Baseline = 66,
    H264_ConstrainedBaseline = 66 | static_cast<int>(H264_Constrained),
    H264_Main = 77,
    H264_Extended = 88,
    H264_High = 100,
    H264_High_10 = 110,
    H264_High_10_Intra = 110 | static_cast<int>(H264_Intra),
    H264_Scalable_Baseline = 83,
    H264_Scalable_High = 86,
    H264_Multiview_High = 118,
    H264_High_422 = 122,
    H264_High_422_Intra = 122 | static_cast<int>(H264_Intra),
    H264_Stereo_High = 128,
    H264_MFC_High = 134,
    H264_MFC_Depth_High = 135,
    H264_Multiview_Depth_High = 138,
    H264_Enhanced_Multiview_Depth_High = 139,
    H264_High_444 = 144,
    H264_High_444_Predictive = 244,
    H264_High_444_Intra = 244 | static_cast<int>(H264_Intra),
    H264_CAVLC_444 = 44,

    VC1_Simple = 0,
    VC1_Main = 1,
    VC1_Complex = 2,
    VC1_Advanced = 3,

    MPEG4_Simple = 0,
    MPEG4_Simple_Scalable = 1,
    MPEG4_Core = 2,
    MPEG4_Main = 3,
    MPEG4_N_Bit = 4,
    MPEG4_Scalable_Texture = 5,
    MPEG4_Simple_Face_Animation = 6,
    MPEG4_Basic_Animated_Texture = 7,
    MPEG4_Hybrid = 8,
    MPEG4_Advanced_Real_Time = 9,
    MPEG4_Core_Scalable = 10,
    MPEG4_Advanced_Coding = 11,
    MPEG4_Advanced_Core = 12,
    MPEG4_Advanced_Scalable_Texture = 13,
    MPEG4_Simple_Studio = 14,
    MPEG4_Advanced_Simple = 15,

    JPEG2000_CStream_Restriction_0 = 1,
    JPEG2000_CStream_Restriction_1 = 2,
    JPEG2000_CStream_No_Restriction = 32768,
    JPEG2000_DCinema_2K = 3,
    JPEG2000_DCinema_4K = 4,

    VP9_0 = 0,
    VP9_1 = 1,
    VP9_2 = 2,
    VP9_3 = 3,

    HEVC_Main = 1,
    HEVC_Main_10 = 2,
    HEVC_Main_Still_Picture = 3,
    HEVC_RExt = 4,
    HEVC_Multiview_Main = 6,
    HEVC_SCC = 9,

    VVC_Main_10 = 1,
    VVC_Main_10_444 = 33,

    AV1_Main = 0,
    AV1_High = 1,
    AV1_Professional = 2,

    MJPEG_Huffman_Baseline_DCT = 0xc0,
    MJPEG_Huffman_Extended_Sequential_DCT = 0xc1,
    MJPEG_Huffman_Progressive_DCT = 0xc2,
    MJPEG_Huffman_Lossless = 0xc3,
    MJPEG_JPEG_LS = 0xf7,

    SBC_MSBC = 1,

    ProRes_Proxy = 0,
    ProRes_LT = 1,
    ProRes_Standard = 2,
    ProRes_HQ = 3,
    ProRes_4444 = 4,
    ProRes_XQ = 5,

    ProRes_Raw = 0,
    ProRes_Raw_HQ = 1,

    ARIB_A = 0,
    ARIB_C = 1,

    KLVA_Sync = 0,
    KLVA_Async = 1,

    EVC_Baseline = 0,
    EVC_Main = 1,

    APV_422_10 = 33,
    APV_422_12 = 44,
    APV_444_10 = 55,
    APV_444_12 = 66,
    APV_4444_10 = 77,
    APV_4444_12 = 88,
    APV_400_10 = 99,
};

struct MediaStreamInfo {
    int index = -1;
    // Global stream index of the paired Enhancement Layer track (-1 = none).
    // Set by demux (e.g. DV multi-track stream group); used by PacketIO to install ELRepackFilter.
    int el_index = -1;
    int64_t start_time = 0;
    int64_t duration = 0;
    int64_t frames = 0;
    // TODO: realtime bit_rate
// stream language is metadata["language"]
    std::unordered_map<std::string, std::string> metadata;
};

#ifndef MEDIAINFO_NO_AUDIO
struct AudioCodecParameters {
    std::string codec; // enum? fourcc<"1234">::value?
    uint32_t codec_tag = 0;
    BufferRef extra; // without padding data
    int64_t bit_rate = 0;
    CodecProfile profile = CodecProfile::Unknown;
    int level = -99;
    float frame_rate = 0;
    int bits_per_coded_sample = 0; // TODO: same as sample size of sample format? remove?
    int bits_per_raw_sample = 0; // TODO: same as sample raw size of sample format? remove?
    AudioFormat::SampleFormat format = AudioFormat::SampleFormat::Unknown; // int?

    AudioFormat::ChannelMap channel_layout;
    int channels = 0;
    int sample_rate = 0;
    int block_align = 0;
    int frame_size = 0; // const samples per channel in a frame
    //initial_padding, trail_padding. webm CodecDelay, CodecPrivate (opus). see qtav 24c8dfbe6a. use delay avcodec56.5.100(be777a8e2)
};

struct AudioStreamInfo : MediaStreamInfo {
    AudioCodecParameters codec;
};
#endif // MEDIAINFO_NO_AUDIO

enum class PixelFormat;
struct VideoCodecParameters {
    std::string codec;
    uint32_t codec_tag = 0;
    BufferRef extra; // without padding data
    int64_t bit_rate = 0;
    CodecProfile profile = CodecProfile::Unknown;
    int level = -99;
    float frame_rate = 0;
    int bits_per_coded_sample = 0; // remove?
    int bits_per_raw_sample = 0; // remove?
    PixelFormat format = PixelFormat(-1);

    int width = 0;
    int height = 0;
    int coded_width = 0; // uninitialized value for ffmpeg is undefined
    int coded_height = 0; //
    int b_frames = 0;
    float par = 1.0f; // pixel aspect ratio

    ColorSpace color_space = {};
    VideoLayer layer = VideoLayer::Base;
// Decoder parameters of a separate EL stream. For single-track Dolby Vision P7 FEL,
// hvcE provides only el->extra; the base layer's own hvcC stays in extra.
    std::shared_ptr<const VideoCodecParameters> el;
    // TODO: field
    // TODO: FF_CODEC_PROPERTY_LOSSLESS, FF_CODEC_PROPERTY_CLOSED_CAPTIONS, FF_CODEC_PROPERTY_FILM_GRAIN
    // TODO: add hdr10+, hdr vivid property
};

struct VideoStreamInfo : MediaStreamInfo {
    VideoCodecParameters codec;
    // stream level side data
    int rotation = 0; // degree need to rotate clockwise
    bool sparse = false;
    BufferRef image;   // audio cover art image data, can be jpeg, png etc.

    HDRMetadata hdr;
    DolbyVisionConfig dovi;
};

struct SubtitleCodecParameters {
    std::string codec;
    uint32_t codec_tag = 0;
    BufferRef extra; // without padding data

    int width = 0;  // display width
    int height = 0; // display height
};

struct SubtitleStreamInfo : MediaStreamInfo {
    SubtitleCodecParameters codec;
};

struct ChapterInfo {
    int64_t start_time = 0;
    int64_t end_time = 0;
    std::string title;
};

// font
struct AttachmentInfo {
    std::string name;
    std::string type; // mime
    BufferRef data;
};

struct ProgramInfo {
    int id;
    std::vector<int> stream; // stream index
    std::vector<int> audio; // track
    std::vector<int> video; // track
    std::vector<int> subtitle; // track
    std::unordered_map<std::string, std::string> metadata; // "service_name", "service_provider"
};

#ifndef MEDIAINFO_NO_AUDIO
class MediaInfo {
public:
    int64_t start_time = 0; // ms. TODO: s, double
    int64_t duration = 0; // ms. 0 for live streams. may change when playing a stream being recorded
    int64_t bit_rate = 0; // when loaded, e.g. in prepare callback, it's the value from container. when running, it's updated to the realtime value
    int64_t size = 0;
    std::string format;
    uint32_t streams = 0;
    std::vector<ChapterInfo> chapters;
    std::unordered_map<std::string, std::string> metadata; // TODO: code page?
    std::vector<AudioStreamInfo> audio;
    std::vector<VideoStreamInfo> video;
    std::vector<SubtitleStreamInfo> subtitle;
    std::vector<AttachmentInfo> attachment;
    std::vector<ProgramInfo> program;
};
#endif //MEDIAINFO_NO_AUDIO
MDK_NS_END
// why build error if declared in namespace?
#ifndef MEDIAINFO_NO_AUDIO
MDK_API std::ostream& operator<<(std::ostream &os, const MDK_NS_PREPEND(MediaInfo)& info);
MDK_API std::ostream& operator<<(std::ostream &os, const MDK_NS_PREPEND(AudioCodecParameters)& info);
#endif // MEDIAINFO_NO_AUDIO
MDK_API std::ostream& operator<<(std::ostream &os, const MDK_NS_PREPEND(VideoCodecParameters)& info);
