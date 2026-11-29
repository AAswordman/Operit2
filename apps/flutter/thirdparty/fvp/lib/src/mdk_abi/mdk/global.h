/*
 * Copyright (c) 2016-2026 WangBin <wbsecg1 at gmail.com>
 * AI participated
 * This file is part of MDK
 * MDK SDK: https://github.com/wang-bin/mdk-sdk
 * Free for opensource softwares or non-commercial use.
 *
 * The above copyright notice and this permission notice shall be included
 * in all copies or substantial portions of the Software.
 */
#pragma once
// pragma once is not standard, the same file(content) in different paths will all be included

#include <cfloat>
#include <cinttypes> //_UINT8_MAX. c++11 <cstdint> defines _STDC_LIMIT_MACROS
#include <climits> // INT_MAX
#include <cstdio>
#include <functional>
#include <limits>
#include <memory>
#include <string>
#include <utility>
#include <variant>

#ifndef MDK_NS
# define MDK_NS mdk
#endif
#define MDK_ABI abi // add abi namespace, indicating the library for developers dependes on c++ abi
#ifdef MDK_ABI
// use inline namespace to ensure the same user code supports both abi and non-abi interfaces, e.g. using namespace MDK_NS, MDK_NS::SomeClass
# define MDK_NS_BEGIN namespace MDK_NS { inline namespace MDK_ABI {
# define MDK_NS_END }}
# define MDK_NS_PREPEND(X) ::MDK_NS::MDK_ABI::X
#else
# define MDK_NS_BEGIN namespace MDK_NS {
# define MDK_NS_END }
# define MDK_NS_PREPEND(X) ::MDK_NS::X
#endif

#define MDK_ABI_VERSION 20261112

#define MDK_VERSION_INT(major, minor, patch) \
    (((major&0xff)<<16) | ((minor&0xff)<<8) | (patch&0xff))
#define MDK_MAJOR 0
#define MDK_MINOR 40
#define MDK_MICRO 1
#define MDK_VERSION MDK_VERSION_INT(MDK_MAJOR, MDK_MINOR, MDK_MICRO)
#define MDK_VERSION_STR MDK_STRINGIFY(MDK_MAJOR) "." MDK_STRINGIFY(MDK_MINOR) "." MDK_STRINGIFY(MDK_MICRO)
#define MDK_VERSION_CHECK(a, b, c) (MDK_VERSION >= MDK_VERSION_INT(a, b, c))

#if defined(_WIN32)
# define MDK_EXPORT __declspec(dllexport)
# define MDK_IMPORT __declspec(dllimport)
# define MDK_LOCAL
#else
# define MDK_EXPORT __attribute__((visibility("default")))
# define MDK_IMPORT __attribute__((visibility("default")))
# define MDK_LOCAL  __attribute__((visibility("hidden"))) // mingw gcc set hidden symbol in a visible class has no effect and will make it visible
#endif

#ifdef BUILD_MDK_STATIC
# define MDK_API
#else
# if defined(BUILD_MDK_LIB)
#  define MDK_API MDK_EXPORT
# else
#  define MDK_API MDK_IMPORT // default is import if nothing is defined
# endif
#endif //BUILD_MDK_STATIC
#define MDK_PRIVATE_API MDK_API

MDK_NS_BEGIN
constexpr double TimeScaleForInt = 1000.0; // ms
constexpr double StreamTimeScaleForInt = 1000.0; // ms. used by stream start time, duration, playback position & duration, seek position etc.
constexpr double FrameTimeScaleForInt = 1000000.0; // us. used by frame, packet timestamp/pts & duration internal convertion
constexpr double TimestampEOS = DBL_MAX;
// use std::isnan() to test a timestamp is invalid
constexpr double TimestampInvalid = std::numeric_limits<double>::quiet_NaN();

constexpr float IgnoreAspectRatio = 0; // stretch, ROI etc.
// aspect ratio > 0: keep the given aspect ratio and scale as large as possible inside target rectangle
constexpr float KeepAspectRatio = FLT_EPSILON; // expand using original aspect ratio
// aspect ratio < 0: keep the given aspect ratio and scale as small as possible outside renderer viewport
constexpr float KeepAspectRatioCrop = -FLT_EPSILON; // expand and crop using original aspect ratio

// The role of an individual video layer.
enum class VideoLayer : uint8_t {
    Base,
    Alpha,
    GainMap,
    DolbyVision, // profile 7 FEL
    Enhancement, // any enhancement layer, exclude Base layer
};

enum class VideoLayers : uint8_t {
    NoLayer = 0,
    Base = 1,
    Enhancement = 2,
    All = 3,
};

/*!
  \brief CallbackToken
  A callback can be registered by (member)function onXXX(callback, CallbackToken* token = nullptr). With the returned token we can remove the callback by onXXX(nullptr, token).
  Non-null callback: register a callback and return a token(if not null).
  Null callback + non-null token: can remove the callback of given token.
  Null callback + null token: clear all callbacks.
 */
using CallbackToken = uint64_t;

struct TimeRange {
    int64_t start;
    int64_t end;
};

/*!
 * \brief is_flag
 * if enum E is of enum type, to enable flag(bit) operators, define
 * \code template<> struct is_flag<E> : std::true_type {}; \endcode
 */
template<typename T> struct is_flag; //
template<typename T>
using if_flag = std::enable_if<std::is_enum_v<T> && is_flag<T>::value>;
template<typename E, typename = if_flag<E>>
constexpr E operator~(E e1) { return E(~std::to_underlying(e1));}
template<typename E, typename = if_flag<E>>
constexpr E operator|(E e1, E e2) { return E(std::to_underlying(e1) | std::to_underlying(e2));}
template<typename E, typename = if_flag<E>>
constexpr E operator^(E e1, E e2) { return E(std::to_underlying(e1) ^ std::to_underlying(e2));}
template<typename E, typename = if_flag<E>>
constexpr E operator&(E e1, E e2) { return E(std::to_underlying(e1) & std::to_underlying(e2));}
// assign in constexpr requires c++14 for clang/gcc, but not msvc(2013+), so the following functions are not constexpr for now. check c++ version?
template<typename E, typename = if_flag<E>>
constexpr E& operator|=(E& e1, E e2) { return e1 = e1 | e2;}
template<typename E, typename = if_flag<E>>
constexpr E& operator^=(E& e1, E e2) { return e1 = e1 ^ e2;}
template<typename E, typename = if_flag<E>>
constexpr E& operator&=(E& e1, E e2) { return e1 = e1 & e2;}
// convenience functions to test whether a flag exists. REQUIRED by scoped enum
template<typename E>
constexpr bool test_flag(E e) { return std::to_underlying(e);}
template<typename E1, typename E2>
constexpr bool test_flag(E1 e1, E2 e2) { return test_flag(e1 & e2);}
template<typename E>
constexpr bool flags_added(E oldFlags, E newFlags, E testFlags) { return test_flag(newFlags, testFlags) && !test_flag(oldFlags, testFlags);}
template<typename E>
constexpr bool flags_removed(E oldFlags, E newFlags, E testFlags) { return !test_flag(newFlags, testFlags) && test_flag(oldFlags, testFlags);}

enum class MediaType : int8_t {
    Unknown = -1,
    Video,
    Audio,
    Subtitle,
    Data, // e.g. timed metadata tracks in ffmpeg 3.2
    Attachment,
    Max,
    Count = Subtitle + 1,
};

static inline constexpr const char* to_string(MediaType type) {
    switch (type) {
    case MediaType::Video: return "video";
    case MediaType::Audio: return "audio";
    case MediaType::Subtitle: return "subtitle";
    case MediaType::Data: return "data";
    case MediaType::Attachment: return "attachment";
    default: return "unknown";
    }
}

/*!
  \brief The MediaStatus enum
  Defines the io status of a media stream,
  Use flags_added/removed() to check the change, for example buffering after seek is Loaded|Prepared|Buffering, and changes to Loaded|Prepared|Buffered when seek completed
 */
enum MediaStatus
{
    NoMedia = 0, // initial status, not invalid. // what if set an empty url and closed?
    Unloaded = 1, // unloaded // (TODO: or when a source(url) is set?)
    Loading = 1<<1, // opening and parsing the media
    Loaded = 1<<2, // media is loaded and parsed. player is stopped state. mediaInfo() is available now
    Stalled = 1<<3, // insufficient buffering or other interruptions (timeout, user interrupt)
    Buffering = 1<<4, // when buffering starts
    Buffered = 1<<5, // when buffering ends
    End = 1<<6, // reached the end of the current media, no more data to read
    Seeking = 1<<7,
    Prepared = 1<<8, // all tracks are buffered and ready to decode frames. tracks failed to open decoder are ignored
    Invalid = 1<<31, //failed to load media because of unsupport format or invalid media source
};
template<> struct is_flag<MediaStatus> : std::true_type {};

/*!
  \brief The State enum
  Current playback state. Set/Get by user
 */
enum class State : int8_t {
    NotRunning,
    Stopped = NotRunning,
    Running,
    Playing = Running, /// start/resume to play
    Paused,
};
typedef State PlaybackState;

static inline constexpr const char* to_string(State value) {
    switch (value) {
    case State::NotRunning: return "Stopped";
    case State::Running: return "Running";
    case State::Paused: return "Paused";
    default: return "?";
    }
}

enum class SeekFlag {
    /// choose one of FromX
    From0       = 1,    /// relative to time 0 // TODO: default, remove
    FromStart   = 1<<1, /// relative to media start position
    FromNow     = 1<<2, /// relative to current position, the seek position can be negative
    Byte        = 1<<5, // internal only?
    Frame       = 1<<6, /* Seek by frame. Seek target is frame count instead of milliseconds. Currently only FromNow|Frame is supported. BUG: avsync */
    /// combine the above values with one of the following
/* KeyFrame forward seek may fail(permission denied) near the end of media if there's no key frame after seek target position*/
    KeyFrame    = 1<<8, /* fast key-frame seek, forward if Backward is not set. It's accurate seek without this flag. Accurate seek is slow and implies backward seek internally.*/
    Fast        = KeyFrame,
    AnyFrame    = 1<<9, // fast, broken image if video format has key frames. TODO: remove? broken
    InCache     = 1 << 10, // try to seek in cache first. useful for speeding up network stream seeking.  Target position must be in range (position(), position() + Player.buffered()]
    Percent     = 1 << 11,

    // Useful if seek backward repeatly, .i.e. target < playback(not buffered) position. result positions may be the same repeatly if seek forward w/ this flag, or seek backward w/o this flag
    // TODO: result timestamp < target timestamp, 1 frame before target
    Backward    = 1<<16, // for KeyFrame seek only. without this flag may result in EPERM error
    IOCompleteCallback = 1 << 17, // invoke seek callback when io seek is completed but not target frame decoded
    NoDrop = 1 << 18, // do not drop pending seek tasks(only keep the latest) if too frequent. FIXME: not all seek requests will be completed
    /// default values
    Default     = KeyFrame|FromStart|InCache
};
template<> struct is_flag<SeekFlag> : std::true_type {};

std::string to_string(SeekFlag flags);

/*!
  \brief SeekError
  Values passed to seek() / Player::seek() callbacks when ret < 0.
  Success returns a non-negative timestamp (ms). Numeric values are ABI-stable;
  new codes are appended with decreasing values.
 */
enum class SeekError : int64_t {
    Failed = -1,         ///< io/demux error, or unspecified seek failure (PacketIO may also pass other negatives)
    Cancelled = -2,      ///< superseded by a newer seek, or unfinished previous seek dropped
    Unloaded = -3,       ///< media unloaded while seeking
    OutOfRange = -4,     ///< target outside A-B range (or past track duration)
    DecodeLoopExit = -5, ///< decode loop exited while seeking (e.g. stop / decoder switch)
    NotReady = -6,       ///< not loaded, stop requested, or no streams
    NoDecoder = -7,      ///< no active decode loop to complete seek/step
    EosReached = -8,     ///< EOS while seeking; no frame produced at target
};


MDK_API int version();
/*!
  \brief abiVersion
  C++ abi dependent internal APIs version. Used by plugins. A plugin must export C function with abiVersion() returned
  \code
  extern "C" MDK_API int mdk_plugin_load() {
    // register custom modules
    return abiVersion();
  }
  \endcode
  If a plugin is loaded, mdk will check abi version the plugin is built against, and warn if does not match current version
 */
MDK_API int abiVersion();

/*!
  \brief javaVM
  Set/Get current java vm. Must set javaVM(vm) before any api, or call System.loadLibrary("mdk") in static initializer.
  \param vm null to get current vm, non-null to set current vm
  \return vm before set
 */
// TODO: mdk/ugl/ugs set/getGlobal(): XDisplay, JavaVM. use std::any or void*?
MDK_API void* javaVM(void* vm = nullptr);

// char* is treated as void*, const char* is string. so use string() ctor when possible
using OptionVal = std::variant<std::monostate, std::string, int, int64_t, float, double, void*>;
/*
 https://github.com/wang-bin/mdk-sdk/wiki/Global-Options
 keys for string/const char* value:
 - "avutil_lib", "avcodec_lib", "avformat_lib", "swresample_lib", "avfilter_lib": path to ffmpeg runtime libraries
 - "plugins_dir", "plugins.dir": plugins directory. MUST set before "plugins" if not in default dirs
 - "plugins": plugin filenames or paths in pattern "p1:p2:p3"
 - "MDK_KEY": license key for your product
 - "MDK_KEY_CODE_PAGE": license key code page used internally(windows only)
 - "ffmpeg.loglevel" or "ffmpeg.log": ffmpeg log level names, "trace", "debug", "verbose", "info", "warning", "error", "fatal", "panic", "quiet", or "${level}=${avclass}" to set AVClass log level(can be multiple times), e.g. "debug=http"
 - "ffmpeg.cpuflags": cpuflags for ffmpeg
 - "logLevel" or "log": can be "Off", "Error", "Warning", "Info", "Debug", "All". same as SetGlobalOption("logLevel", int(LogLevel))
 - "profiler.gpu": "0" or "1"
 - "R3DSDK_DIR": R3D dlls dir. default dir is working dir
 - "d3d11.device": string of ID3D11Device*, global d3d11 device used by decoders and renderers. if value is "1", create an internal device as global device
 - "subtitle.fonts.dir": extra fonts dir for subtitle renderer
 - "subtitle.fonts.file": default subtitle font as fallback. can be an asset path for android
 - "subtitle.fonts.family": default subtitle font family as fallback

  keys for int value:
  - "videoout.clear_on_stop": 0/1. clear renderer using background color if playback stops. TODO: Player.setProperty()
  - "videoout.buffer_frames": N. max buffered frames to in the renderer
  - "videoout.hdr": auto send hdr metadata to display. overrides Player.set(ColorSpace)
  - "subtitle.seek_on_switch": 0/1. seek to current position when switching embedded subtitle tracks (default 1)
  - "logLevel" or "log": raw int value of LogLevel
  - "profiler.gpu": true/false, 0/1
  - "demuxer.io": use io module for demuxer
        - 0: use demuxer's internal io
        - 1: default. prefer io module
        - 2: always use io module for all protocols
  - "demuxer.live_eos_timeout": read error if no data for the given milliseconds for a live stream. default is 5000

  keys for float value:
  - "gpu.target_peak": finite positive float HDR target peak in nits. A value of 0 selects the default peak.
    Set before creating renderers; shared by all outputs, no live refresh. Applies to PQ, HLG and extended-range shader outputs.
    Hardware VideoProcessor conversions do not consume this option.
    Extended sRGB, Display P3 and linear BT.2020 use sdr.white nits for linear 1.0. scRGB uses 80 nits. gpu.tmo=No disables highlight compression.
    This setting applies to shader output. Managed HDR10 outputs can still forward source metadata when videoout.hdr10_metadata is enabled.
  - "sdr.white": sdr white level. usually it's 203, but some obs-studio default value is 300, so let user set the value

  keys for void* value(must ensure ptr content is always valid because we only stores ptr):
  - "jvm", "JavaVM": JavaVM*. android only. Required if not loaded by System.loadLibrary()
  - "android.app.Application" or "android.content.Context": jobject. android only. automatically set when setting JavaVM.
  - "X11Display": x11 Display*
  - "DRMDevice": drm device path, for vaapi
  - "DRMFd": drm fd, for vaapi
  - "d3d11.device": ID3D11Device*, global d3d11 device used by decoders and renderers. if value is 1, create an internal device as global device
 */
MDK_API OptionVal SetGlobalOption(const char* key, OptionVal value);
MDK_API const OptionVal& GetGlobalOption(const char* key);
MDK_API OptionVal GetGlobalOptionOr(const char* key, const OptionVal& defaultVal = {});

/*!
  \brief OptionListener
  \return true if is processed and should stop dispatching.
 */
using OptionListener = std::function<bool(const char*, const OptionVal&)>;
MDK_API void OnGlobalOptionChanged(const OptionListener& cb, CallbackToken* token = nullptr);

enum LogLevel {
    Off,
    Error,
    Warning,
    Info,
    Debug,
    All
};
MDK_API void setLogLevel(LogLevel value);
MDK_API LogLevel logLevel();
/* \brief setLogHandler
  If log handler is not set, i.e. setLogHandler() was not called, log is disabled.
  Set environment var `MDK_LOG=1` to enable log to stderr.
  If set to non-null handler, logs that >= logLevel() will be passed to the handler.
  If previous handler is set by user and not null, then call setLogHandler(nullptr) will print to stderr, and call setLogHandler(nullptr) again to silence the log
  To disable log, setLogHandler(nullptr) twice is better than simply setLogLevel(LogLevel::Off)
*/
MDK_API void setLogHandler(const std::function<void(LogLevel, const char*)>& );

/*
  events:
  {timestamp(ms), "render.video", "1st_frame"}: when the first frame is rendererd
  {error, "decoder.audio/video/subtitle", "open", stream}: decoder of a stream is open, or failed to open if error != 0. TODO: do not use "open"?
  {0, "decoder.video", decoderName, stream}: video decoder change
  {error, "decoder.video", errorDetail }: video decoder error when decoding
  {track, "decoder.video", "size", {width, height}}: video decoder output size change. MediaInfo.video[track].codec.width/height also changes.
  {track, "video", "size", {width, height}}: video frame size change before rendering, e.g. change by a filter. MediaInfo.video[track].codec.width/height does not change.
  {progress 0~100, "reader.buffering"}: error is buffering progress
  {0/1, "thread.audio/video/subtitle", stream}: decoder thread is started (error = 1) and about to exit(error = 0)
  {error, "snapshot", saved_file if no error and error string if error < 0}
  {0, "cc"}: closed caption found
  {0, "metadata"}: metadata update. new metadata can be read from Player.mediaInfo().metadata
  {count, "cache.ranges"}: buffered time ranges added, dropped or merged. count is ranges count
  {error, "record", "start"}: error < 0, ok: error >= 0
  {error, "record", "write"}: error < 0, ok: error >= 0
*/
class MediaEvent {
public:
    int64_t error = 0; // result <0: error code(fourcc?). >=0: special value depending on event
    std::string category;
    std::string detail; // if error, detail can be error string

    union {
        struct {
            int stream;
        } decoder;
        struct {
            int width;
            int height;
        } video;
    };
};
/*!
  \brief MediaEventListener
  \return true if event is processed and should stop dispatching.
 */
using MediaEventListener = std::function<bool(const MediaEvent&)>;

static const int64_t kTimeout = 10000;
/*!
  \brief TimeoutCallback
  \param ms elapsed milliseconds
  \return true to abort current operation on timeout.
  A null callback can abort current operation.
  Negative timeout infinit.
  Default timeout is 10s
 */
using TimeoutCallback = std::function<bool(int64_t ms)>;

/*!
  \brief PrepareCallback
  \param position in callback is the actual position, or <0 (TODO: error code as position) if prepare() failed.
  \param boost in callback can be set by user to boost the first frame rendering
  \return false to unload media immediately when media is loaded and MediaInfo is ready, true to continue.
    example: always return false can be used as media information reader
 */
using PrepareCallback = std::function<bool(int64_t position, bool* boost)>;

/*!
  \brief MediaStatusCallback
  \return true. false is used internally by setNextMedia(if MediaStatus::End flag is set, unload the media)
 */
using MediaStatusCallback = std::function<bool(MediaStatus oldValue, MediaStatus newValue)>;

/*!
  \brief VideoEffect
  per video renderer effect. set via Player.set(VideoEffect effect, const float&);
  Only one(the last call) of ScaleChannels or ShiftChannels will be applied
 */
enum class VideoEffect {
    Brightness,   /* [-1.0f, 1.0f] */
    Contrast,     /* [-1.0f, 1.0f] */
    Hue,          /* [-1.0f, 1.0f] */
    Saturation,   /* [-1.0f, 1.0f] */
    ScaleChannels,  /* {Sr, Sg, Sb}, Sx: [0, 1.0f]. no scale: {1.0f, 1.0f, 1.0f} */
    ShiftChannels,  /* {Sr, Sg, Sb}, Sx: [-1.0f, 1.0f]. no shift: {.0f, .0f, .0f} */
    Count,
};

struct RenderStatistics {
    double time;       // currently visible frame timestamp
    uint8_t cached;     // cached frames in renderer. NOT including video filter queue
    uint32_t drop;       // number of frames dropped in renderer. reset on seek
    uint32_t updateDelay; // delay(ms) between draw and request
    uint32_t cpuTimeAvg; // time to draw a frame in us
    uint32_t cpuTimePeak;
    uint32_t gpuTimeAvg; // time(us) to draw a frame by gpu
    uint32_t gpuTimePeak;
    uint32_t updateIntervalAvg; // interval of rendering new frames
    uint32_t updateIntervalPeak;
};
MDK_NS_END

// little-endian fourcc
constexpr uint32_t operator ""_fourcc(const char* name, size_t len) {
    return uint32_t(name[0]) | (uint32_t(name[1]) << 8) | (uint32_t(name[2]) << 16) | (uint32_t(name[3]) << 24);
}

static inline std::string fourcc_name(uint32_t f) {
    char s[11] = { '\'', char(f & 0xff), char((f>>8)&0xff), char((f>>16)&0xff), char((f>>24)&0xff), '\''};
    for (int i = 1; i < 5; ++i)
        if (!s[i])
            return {s, (size_t)snprintf(s, std::size(s), "%#X", f)};
    return {s, 6};
}

// big-endian fourcc. e.g. apple '1234'
constexpr uint32_t operator ""_FOURCC(const char* name, size_t len) {
    return uint32_t(name[3]) | (uint32_t(name[2]) << 8) | (uint32_t(name[1]) << 16) | (uint32_t(name[0]) << 24);
}

static inline std::string FOURCC_name(uint32_t f) {
    char s[11] = { '\'', char((f>>24)&0xff), char((f>>16)&0xff), char((f>>8)&0xff), char(f & 0xff), '\''};
    for (int i = 1; i < 5; ++i)
        if (!s[i])
            return {s, (size_t)snprintf(s, std::size(s), "%#X", f)};
    return {s, 6};
}
#if (_MSC_VER + 0) >= 1500
# define VC_NO_WARN(number)       __pragma(warning(disable: number))
#else
# define VC_NO_WARN(number)
#endif

VC_NO_WARN(4251) /* class 'type' needs to have dll-interface to be used by clients of class 'type2' */

#if defined(_MSC_VER)
#define MDK_FUNCINFO __FUNCSIG__
#define MDK_NOVTBL __declspec(novtable)
#else
#define MDK_FUNCINFO __PRETTY_FUNCTION__
#define MDK_NOVTBL
#endif
#define MDK_STRINGIFY(X) _MDK_STRINGIFY(X)
#define _MDK_STRINGIFY(X) #X

#ifdef WINAPI_FAMILY
# include <winapifamily.h>
# if !WINAPI_FAMILY_PARTITION(WINAPI_PARTITION_DESKTOP)
#   define MDK_WINRT 1
# endif
#endif


# define MDK_PLUGIN_STATIC(name) extern "C" MDK_API int mdk_plugin_load_##name()
#ifdef BUILD_MDK_STATIC
# define MDK_PLUGIN(name) MDK_PLUGIN_STATIC(name)
#else
# define MDK_PLUGIN(name) extern "C" MDK_API int mdk_plugin_load()
#endif

#if defined(_MSC_VER)
# define MDK_WARNING_PUSH                   __pragma(warning(push))
# define MDK_WARNING_POP                    __pragma(warning(pop))
# define MDK_WARNING_DISABLE(warningNumber) __pragma(warning(disable : warningNumber))
# define MDK_WARNING_DISABLE_deprecated     MDK_WARNING_DISABLE(4996)
#elif defined(__GNUC__) || defined(__clang__) // GCC => clang
# define MDK_DO_PRAGMA(X) _Pragma(#X)
# define MDK_WARNING_PUSH                   MDK_DO_PRAGMA(GCC diagnostic push)
# define MDK_WARNING_POP                    MDK_DO_PRAGMA(GCC diagnostic pop)
# define MDK_WARNING_DISABLE(warningName)   MDK_DO_PRAGMA(GCC diagnostic ignored #warningName)
# define MDK_WARNING_DISABLE_deprecated     MDK_WARNING_DISABLE(-Wdeprecated-declarations)
#else
# define MDK_WARNING_PUSH
# define MDK_WARNING_POP
# define MDK_WARNING_DISABLE_deprecated
#endif
