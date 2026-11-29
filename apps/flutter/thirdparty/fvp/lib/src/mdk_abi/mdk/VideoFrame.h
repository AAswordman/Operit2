/*
 * Copyright (c) 2012-2026 WangBin <wbsecg1 at gmail.com>
 * AI participated
 * Original code is from QtAV project
 */
#pragma once
#include "Buffer.h"
#include "VideoBuffer.h"
#include "VideoFormat.h"
MDK_NS_BEGIN
class ColorSpace;
struct MasteringMetadata;
struct ContentLightMetadata;
struct HDRMetadata;
struct HDRDynamicMetadata;
struct RawMetadata;
struct GainMapMetadata;
class VideoProcessor;
/*!
  \brief The VideoFrame class
  Describe how video data should be presented.
  TODO: strideX(), strideY()
 */
namespace drm {
    struct Frame;
}
class MDK_API VideoFrame
{
public:
    using Format = VideoFormat;

    enum FieldStruct : uint8_t {
        Progressive,
        TopBottom, // odd lines(top field) first: 1, 3, 5...
        BottomTop, // even lines(bottom field) then: 2, 4, 6
    };

    /*!
    \brief Layer
    The layer of a video frame. Only 1 non-base layer is allowed
    */
    using Layer = VideoLayer;

    VideoFrame();
    VideoFrame(const VideoFormat& format);
    /*!
     * \brief VideoFrame
     * Construct a video frame for given format, size. If strides is not null, a single contiguous memory for all planes will be allocated.
     * If data is not null, data is copied to allocated memory.
     * \param width visual width
     * \param height visual height
     * \sa setBuffers
        NOTE: Unlike setBuffers(), no memory is allocated for null strides.
     */
    VideoFrame(int width, int height, const VideoFormat& format, int* strides/*in/out*/ = nullptr, uint8_t const** const data/*in/out*/ = nullptr);
    /*!
      \brief VideoFrame
      Construct a video frame from an existing native buffer, knowing it's parameters. No host memory for video data is allocated.
      If addBuffer() is called later, the frame contains both native buffer and host memory buffer.
      TODO: tell sw/hw buffer. what if have both hw & sw?
      A native buffer is not always a hardware accelerated buffer, it also can be a host memory buffer from existing object (of another api).
      To indicate it's host memory sw buffer, call addBuffer(shared_ptr<BufferView>,...) after frame is constructed.
      \param width visual width
      \param height visual height
      \param strides array of plane strides. If null, assuming there's no padded data in each line
     */
    VideoFrame(int width, int height, const VideoFormat& format, const NativeVideoBufferRef& buf, const int* strides = nullptr);
    ~VideoFrame();

    // DO NOT access a moved-from frame until it has been assigned a new frame.
    VideoFrame(const VideoFrame&) = default;
    VideoFrame& operator=(const VideoFrame&) = default;
    VideoFrame(VideoFrame&&) noexcept = default;
    VideoFrame& operator=(VideoFrame&&) noexcept = default;

    const VideoFormat& format() const;
    bool isValid() const;
    explicit operator bool() const { return isValid();}

/*!
  \brief buffer
  buffer of plane. A frame created with NativeVideoBufferRef will have buffers without data, i.e. buffer(i)->data() is null
 */
    Buffer2DRef buffer(int plane = 0) const;
    /*!
     * \brief addBuffer
     * Add buffer of nth plane. Takes the ownership. The old buffer will be released.
     * \param plane <0: fill to the 1st empty buffer plane.
     * \return false if plane is out of range
     */
    bool addBuffer(const Buffer2DRef& buf, int plane = -1);
/*!
  \brief addBuffer
  Add an external buffer to nth plane, store external buffer data ptr. The old buffer will be released if stride > 0, otherwise will make a copy of flipped data
  \param data external buffer data ptr
  \param stride stride of data. if =0, it's the stride of current format at this plane. if < 0, it's vertically flipped data, buf and bufDeleter can be null
  \param buf external buffer ptr. user should ensure the buffer is alive before frame is destroyed. can be null if stride < 0.
  \param bufDeleter to delete buf when frame is destroyed. can be null if stride < 0.
  \param plane buffer plane, or the 1st empty buffer plane if < 0.
  If both buf and bufDeleter are null, data is copied
 */
    bool addBuffer(const uint8_t* data, int stride, int plane = -1, void* buf = nullptr, void (*bufDeleter)(void** pBuf) = nullptr);

    /*!
       \brief setBuffers
       Add buffers with data copied from given source. Unlike constructor, a single contiguous memory for all planes is always allocated.
       If data is not null, data is copied to allocated memory.
       \param data array of source data planes, array size MUST >= plane count of format if not null. Can be null and allocate memory without copying.
       NOTE: data[i] will be filled with allocated plane address if necessary(data != null).
       If data[0] != null but data[i] == null, assume copying from contiguous source data.
       \param strides array of plane strides, size MUST >= plane count of format if not null. Can be null and strides[i] can be =0 indicating no padding bytes (for plane i).
       Can be < 0 if data is vertically flipped, then VideoFrame will flip it back and set stride to positive
       NOTE: strides[i] will be filled with allocated plane i stride if necessary(strides[i] <= 0)
     */
    void setBuffers(uint8_t const** const data, int* strides/*in/out*/ = nullptr);

    void setNativeBuffer(const NativeVideoBufferRef& nbuf);
    NativeVideoBufferRef nativeBuffer() const;
    /*!
     * \brief width
     * \return The given plane width (with padded data for aligment reason). Or frame width if plane is invalid
     */
    int width(int plane = -1) const;
    int height(int plane = -1) const;
    // TODO: remove bytesPerLine(int), use buffer(int)->stride?
    /*!
     * \brief bytesPerLine
     * \return the stride of given plane. The same as buffer(plane)->stride()
     */
    int bytesPerLine(int plane = 0) const;
    /*!
     * \brief effectiveBytesPerLine
     * The plane bytes contains valid image data without padded data for alignment reason
     */
    int effectiveBytesPerLine(int plane = 0) const;
    /*!
     * \brief effectiveBytesPerLineNormalized
     * \return effectiveBytesPerLine(plane)/stride(plane)
     */
    double effectiveBytesPerLineNormalized(int plane = 0) const;

    // display attributes
/*!
    \brief pixelAspectRatio
    it's sample_aspect_ratio in ffmpeg
    dar = par * width()/height()
*/
    VideoFrame& pixelAspectRatio(float value);
    float pixelAspectRatio() const;

    VideoFrame& setTimestamp(double t);
    double timestamp() const;
    // duration: currently not used. default is 0.
    VideoFrame& setDuration(double t);
    double duration() const;

    VideoFrame& setFieldStruct(FieldStruct value);
    FieldStruct fieldStruct() const;

/*!
  \brief displayIntent
  Copy this frame's display color space and HDR static metadata if they differ
  from the values already in \a cs / \a hdr.
  Display color space is derived from the stored encoding (colorSpace with
  guess false), then GainMap presentation overlay if applicable. Dolby Vision
  already rewrites the stored CS in set(). HDR mastering / content-light /
  dynamic metadata are the stored bitstream values.
  VideoOutput must compare with the same unguessed display intent.
  \param cs in/out comparison and copy destination. must not be null
  \param hdr in/out HDR metadata destination. ignored if null
  \return true if different and copied
*/
    bool displayIntent(ColorSpace* cs, HDRMetadata* hdr = nullptr) const;

    VideoFrame& setColorSpace(const ColorSpace& cs, bool frameLevel);
/*!
  \brief colorSpace
  Query or fill this frame's stored encoding color space (base / pixel data).
  What setColorSpace() wrote, or BT.2100 PQ after set(Dolby Vision). No GainMap
  presentation overlay — use displayIntent() for swapchain / auto-HDR.
  \param cs if null, only the return value is used. if not null, filled from
  the stored color space
  \param guess fill invalid/unspecified members from format and resolution.
  ignored when \a cs is null
  \return true if the stored color space is frame-level (setColorSpace
  frameLevel, or Dolby Vision). false means stream-level / unspecified
*/
    bool colorSpace(ColorSpace* cs = nullptr, bool guess = false) const;
    /*!
      \brief rotation
      the angle by which the transformation should rotate the frame counterclockwise. range is [0, 360)
     */
    VideoFrame& setRotation(int degree, bool sei);
    // return: true if it's from SEI(per-frame), false otherwise
    int rotation(bool* sei = nullptr) const;

/*
  \brief flip
  flip the frame vertically. used by stride < 0 input
*/
    VideoFrame& flip(bool value);
    bool flip() const;

    VideoFrame& setMasteringMetadata(const MasteringMetadata& value, bool sei);
    // return: true if it's from SEI(per-frame), false otherwise
    bool masteringMetadata(MasteringMetadata* value = nullptr) const;

    VideoFrame& setContentLightMetadata(const ContentLightMetadata& value, bool sei);
    // return: true if it's from SEI(per-frame), false otherwise
    bool contentLightMetadata(ContentLightMetadata* value = nullptr) const;

    // only one of HDR dynamic, raw, and gain-map metadata is active; a later set() replaces the previous
    // Dolby Vision also sets the stored color space to BT.2100 PQ (stream may still signal SDR)
    VideoFrame& set(const HDRDynamicMetadata& value);
    const HDRDynamicMetadata* hdrDynamicMetadata() const;

    VideoFrame& set(const RawMetadata& value);
    const RawMetadata* rawMetadata() const;

    // Gain-map metadata lives on the base frame; decoded map pixels are Layer::GainMap
    VideoFrame& set(const GainMapMetadata& value);
    const GainMapMetadata* gainMapMetadata() const;

/*!
  \brief layer
  for Base layer, return this
  passing an invalid frame to set() removes that non-base layer (Enhancement clears any)
  GainMap / DolbyVision attach decoded auxiliary pixels only; typed metadata uses set(GainMapMetadata) etc. on the base
  \param realKey for Enhancement layer key, return the enhancement layer frame, result realKey is the actual layer key
  \param tryMerge try to merge the frame with the current frame if possible, e.g. alpha layer can merge with base layer if they have the same format and size.
*/
    VideoFrame& set(Layer key, const VideoFrame& frame, bool tryMerge = true);
    const VideoFrame* layer(Layer key, Layer* realKey = nullptr) const;

    /*!
     * \brief clone
     * Create an independent frame state. Native buffers are reference-counted and remain shared.
     * \param cloneBuffers deep-copy host-memory plane buffers if true; share them if false
     */
    VideoFrame clone(bool cloneBuffers = true) const;

    /*!
     * Deep copy. Given the format, width and height, plane addresses and line sizes.
     FIXME: NOT IMPLEMENTED
     */
    VideoFrame copy() const;
    /*!
     * \brief to
     * The result frame data is always on host memory. If video frame data is already in host memory, and the target parameters are the same, then return the current frame.
     FIXME: NOT IMPLEMENTED
     */
    VideoFrame to(const VideoFormat& fmt, int dstW, int dstH, float srcX, float srcY, float srcW, float srcH, bool normalized = false) const;
    //bool to(const VideoFormat& fmt, uint8_t *const dst[], const int dstStride[], int dstW, int dstH, float srcX, float srcY, float srcW, float srcH, bool normalized = false) const;

    /*!
     * \brief to
     * The result frame data is always on host memory. If it's already on host memory and the same as target format, return the current frame.
     * NOTE: compressed input/output formats are not supported
     * \param fmt output format. if invalid, same as format()
     * \param width output width. if invalid(<=0), same as width()
     * \param height output height. if invalid(<=0), same as height()
     * \param cs output color space. if nullptr, default color space is used(not input)
     * \param vp Use a given VideoProcessor or from VideoProcessor pool if null to convert frame
     * if all output parameters(invalid) are the same as input, return self
     * if no data, simply return an empty frame with target fmt and width/height
     * \return Invalid frame if failed
     * TODO: VideoProcessor**
     */
    VideoFrame to(const VideoFormat& fmt, int width = -1, int height = -1, const ColorSpace* cs = nullptr, VideoProcessor* vp = nullptr) const;
    /*!
     * \brief to
     * The result frame data is always on host memory. If it's already on host memory and the same as out frame format and other parameters, return the current frame.
     * If buffers of out frame is set, the result data will fill into the given buffers.
     * \param out output frame with at least 1 desired parameter of format, size etc.
     * \param vp Use a given VideoProcessor or from VideoProcessor pool if null to convert frame
     * \return false if failed
     */
    bool to(VideoFrame* out, VideoProcessor *vp = nullptr) const;
    // TODO: VideoFrame& as(...) inplace convert, implemented by to()
    // TODO: to/fromGL/Vk/Metal/D3D11/DXGI/CUDA/DRM/VASurface/Host(...). toHost(...).to(...). guarded by special macros defined in corresponding headers. unmap in dtor. share/copy option
/*!
  \brief id
  id of object. because of explicitly sharing, shared objects have the same id.
 */
    int64_t id() const;
    //void detach(); // detach private data, including all ref counted objects, e.g. NativeVideoBufferRef(how?) and BufferRef
    long use_count() const { return d.use_count();}
/*!
  \brief save
  Saves the frame to the file with the given fileName, using the given image file format and quality factor.
  Save the original frame data if:
  - fileName extension is the same as format().name()
  - fileName has no extension, and format is null
  - format is the same as format().name()
  \param fileName
  \param format if null, guess the format by fileName's suffix
  \param quality must be in the range 0.0 to 1.0 or -1. Specify 0 to obtain small compressed files, 100 for large uncompressed files, and -1 (the default) to use the default settings.
  \returns true if the frame was successfully saved; otherwise returns false.
 */
    bool save(const char* fileName, const char* format = nullptr, float quality = -1) const;

    VideoFrame& setMetadata(std::string_view key, const std::string& value);
/*!
  \brief metadata
  - if format().hasPalette(), there is "palette" metadata
  - requires decoder property "sei=1", i.e. `Player.setProperty("video.decoder", "sei=1")`. key ".sei.$type" metadata returns rbsp data of SEI type if exists, for example user data unregistered SEI message type 5 is ".sei.5".
*/
    const std::string& metadata(std::string_view key) const;

/*!
  \brief metadata
  visit metadata key value pairs
  \param return false to stop, true to continue
*/
    VideoFrame& metadata(std::function<bool(std::string_view, const std::string&)>&& cb);
/*!
  \brief onDestroy
  \param cb callback to be invoked before destroying current buffers
 */
    VideoFrame& onDestroy(std::function<void()>&& cb);

#if (_WIN32 + 0)
/*!
  \brief get
  Get the d3d resource from the frame
  \param dev d3d11 device. if not null and underlying resource is not d3d11, then will create resources from dev, each resource array size is res->subResource(not array if 0)
  \return true if success
 */
    bool get(DX11Resource* res, ID3D11Device* dev = nullptr) const;
    // TODO: get(..., pool*)

/*
  \brief from
  construct a VideoFrame from a d3d resource
  \param width frame width. if <=0, will guess from res
  \param destroy callback to be invoked before destroying the frame
*/
    static VideoFrame from(NativeVideoBufferPool::Ptr* pool, const DX11Resource& res, int width = 0, int height = 0);
#   if !(MDK_WINRT + 0)
    static VideoFrame from(NativeVideoBufferPool::Ptr* pool, const DX9Resource& res, int width = 0, int height = 0);
#   endif // !(MDK_WINRT + 0)
#endif // (_WIN32 + 0)
#if (__APPLE__ + 0)
#endif
    static VideoFrame from(NativeVideoBufferPool::Ptr* pool, const VAAPIResource& res, int width = 0, int height = 0);
    static VideoFrame from(NativeVideoBufferPool::Ptr* pool, const CUDAResource& res, int width = 0, int height = 0);
    static VideoFrame from(NativeVideoBufferPool::Ptr* pool, const drm::Frame& res, int width = 0, int height = 0);

private:
    class Private;
    std::shared_ptr<Private> d;
};

inline bool operator<(const VideoFrame& f1, const VideoFrame& f2) {
    return f1.timestamp() < f2.timestamp();
}

MDK_NS_END
