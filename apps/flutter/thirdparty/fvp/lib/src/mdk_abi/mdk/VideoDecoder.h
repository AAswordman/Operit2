/*
 * Copyright (c) 2012-2026 WangBin <wbsecg1 at gmail.com>
 * AI participated
 * Original code is from QtAV project
 */
#pragma once
#include "Property.h"
#include "Buffer.h"
#include <vector>

MDK_NS_BEGIN
class Packet;
struct VideoCodecParameters;
class VideoFrame;
/*!
 * \brief The VideoDecoder class
 * Designed for async implementation.
 * TODO: decoder parameter change callback (sw<=>hw)
 */
class MDK_API MDK_NOVTBL VideoDecoder : public Property
{
public:
    using Property::set; // for template
    using Property::get;

    static bool registerOnce(const char* name, std::function<VideoDecoder*()>&& creator);
    static const std::vector<std::string>& registered();

    using Ptr = std::unique_ptr<VideoDecoder, std::function<void(VideoDecoder*)>>;
    /*!
     * \brief create
     * unique_ptr object returned by create(). VideoDecoder is automatically closed before destroyed
     * \param name case sensitive. can be "FFmpeg", "AMediaCodec", "MediaCodec", "MediaCodecHW", "VT", "VideoToolbox", "VideoToolboxHW", "MMAL", "MFT", "D3D11", "DXVA", "VAAPI", "VDPAU", "CUDA", "NVDEC", "CedarX".
     * \param par set par for created decoder. if name is "auto" or null, will select the best decoder.
     */
    static Ptr create(const char* name = nullptr, const VideoCodecParameters* par = nullptr);

    VideoDecoder(const VideoDecoder&) = delete;
    VideoDecoder& operator=(const VideoDecoder&) = delete;
    virtual ~VideoDecoder();
    virtual const char* name() const = 0;
/*!
  \brief codecs
  \return supported codec names
 */
    //TODO: virtual std::set<std::string> codecs() const = 0;
    bool isOpen() const;
    virtual bool open() = 0;
    virtual bool close() = 0;
/*!
  \brief flush
  Buffered frames will be empty. The implementation must call onFlush() before exiting flush().
  \return false if isOpen() is false or error occured
 */
    virtual bool flush() = 0;

/*!
  \brief Reset decoder output state, optionally flushing the backend decoded picture buffer (DPB).
  \param dpb If true, flush the backend DPB as well. If false, keep the backend DPB for continued decoding.
  For an in-queue seek that uses flush(false), the caller keeps its packet queue and continues feeding the remaining
  packets without resubmitting input already consumed by the decoder. The backend may still output pictures from that input.
 */
    bool flush(bool dpb);

    //void applyFilters(); // packet(bitstream) filters, MUST be called before decode() for each Packet
/*!
  \brief process
  Public entry for feeding a packet. Outputs of Packet.discard packets are decoded for reference state but not presented. Calls decode().
  decode() may not output all frames if backend is using sync api, otherwise maybe too many frames cached in decoder w/o consumed by renderer
  , then no output buffer left in backend decoder and result in endless waiting for acquiring an output buffer(e.g. MFT).
  \param pkt sample to decode. pkt.isEnd() indicates decoding end, and should drain outputs. Processing subsequent samples will fail.
  \return For data packets, 0 if consumed or dropped, < 0 on error, and a positive byte count (except INT_MAX) if input must be retried.
  Skip and DecodeOriginal forward decode()'s result for the original input. Retry with its remaining bytes.
  DecodeProcessed keeps the remaining prepared bytes internally. A retry returns the full size of the original input, so resubmit that packet unchanged.
  For EOS, return 0 to let the caller take output and retry. INT_MAX means both the backend and any separate enhancement decoder have finished draining.
  Frames handled by onFrame() are not queued; use take() to consume frames not handled by the callback.
  sync api + async backend api: VT, CUDA, AMediaCodec.
  sync api + sync backend api: MFT, AMediaCodec. decode() must processOutput() at most once when necessary before filling input packet, and call processOutput() only once after filling input packet to ensure frame queue is not empty.
 */
    int process(const Packet& pkt);
/*!
  \brief take
  Take a decoded frame and return frame count before this call.
  Calls to take(), process(), open(), flush(), and close() must be serialized by the caller.
  Backend output callbacks may submit frames concurrently with take().
  Metadata is already processed before queueing; take() waits within a bounded window for separately decoded EL and attaches it when available.
  TODO: block if no output? 1st output may need many inputs
  \code
  dec->process(pkt);
  while (dec->take(&f) > 0) { ... }
  \endcode
  \param frame output frame. if null, just return the frame count, no actual frame take
  \return available frame count before take
 */
    int take(VideoFrame* frame);

/*!
  \brief onFrame
  Called before a decoded or restored seek frame is queued.
  Metadata processing is complete before the callback; restored seek frames retain their previously attached metadata.
  The callback does not wait for separately decoded enhancement layers (EL). Such layers are matched in take(),
  so returning true bypasses that matching. Backend-provided or previously attached layers may already be present.
  \param cb callback receiving the frame. Return true if handled; false queues it for take(). An empty callback clears registration.
*/
    void onFrame(std::function<bool(const VideoFrame&)>&& cb);

    void set(const VideoCodecParameters& par);
    const VideoCodecParameters& parameters() const;
/*!
  \brief dropFramesUntil
  The decoded frame will be dropped(if property "drop" == 1 or default) until the given timestamp. The decoder can also optimize by skip decoding certain packets(avcodec).
  Useful for accurate seeking. Dropping audio frames can speed up avsync after seek.
  The value is reset in flush().
  \timestamp 0: no drop; type max: always skip decoding non-ref; +: skip decoding non-ref until timestamp.
  - timestamp > 0: will cache the last decoded frame <= timestamp and drop other previously decoded frames, then dropFramesUntil(0) will restore the last decoded frame.
    Used by 1) accurate seek to >= EOS: MUST call dropFramesUntil(0) after decode EOS packet to take the last frame.
            2) music with cover image prepare from pos > 0: the frame should not be dropped even if media timestamp=start_time+pos > decoded pts
 */
    void dropFramesUntil(double timestamp);
    double dropFramesUntil() const;
/*!
  \brief onDrop
  Called when a packet is dropped. Drop reason can be (dropFramesUntil() > 0 && dropOption() == Auto), or dropOption() is not None and Auto
  \param cb callback function. parameter is the timestamp of the dropped packet.
*/
    using DropCallback = std::function<void(double timestamp)>;
    void onDrop(DropCallback&& cb);
    // decoder is reinitialized when resolution is changed, decoder may change between sw and hw, or 1 hw to another
    void onDecoderChange(std::function<void(const char*)>&& cb);
/*!
  \brief decoded
  Number of frames submitted to frameDecoded(), including frames dropped during seeking or handled by onFrame().
  Frames still buffered by the backend or its reordering component are not counted.
  In sync api mode, take() may process backend output and update this count.
*/
    int decoded() const;
protected:
/*!
  \brief decode
  Backend override. Callers must use process(). See process() for contract and return codes.
  For data packets, a positive remaining byte count other than INT_MAX must not exceed the size of the buffer passed to decode().
  Before returning an error, release any backend objects retained for retrying this input.
  The implementation must call frameDecoded() when a frame is available.
 */
    virtual int decode(const Packet& pkt) = 0;
// Called before onFlush()/onClose() clear base output state, including soft flush(bool).
// Implementations reset their own output buffers and invalidate old asynchronous submissions here.
// Control operations process()/flush()/close() must be serialized while output callbacks may remain in flight.
    virtual void resetFrameOutput() {}
    virtual bool processOutput(int timeout = 0) { return true;}

    /*!
     * \brief onOpen
     * Used by implementations. Call this when open() successfuly
     */
    void onOpen();
    /*!
     * \brief isCodecExcluded
     * Return whether parameters().codec is listed by the "exclude" or legacy "blacklist" property.
     * Implementations supporting this property should call this before initializing backend resources and return false from open().
     */
    bool isCodecExcluded() const;
    /*!
     * \brief onClose
     * Used by implementations. Call this when close() successfuly.
     * Backend output must have stopped or been invalidated before base output state is cleared.
     */
    void onClose();
    /*!
     * \brief onFlush
     * Used by implementations. Call this in flush()
     */
    void onFlush();
    /*!
     * \brief frameDecoded
     * Deliver the decoded frame in presentation order to onFrame() or the queue and consume it. Call this in decode() or a backend output callback.
     * Implementations must serialize submissions in presentation order, reordering first if necessary.
     * DO NOT access frame after this call until it has been assigned a new frame.
     * \param frame frame to deliver
     */
    void frameDecoded(VideoFrame&& frame);
    // Called by implementations when decoder is initialized. If the name is changed, e.g. sw/hw decoder switch because of resolution change, callback registered in onDecoderChange() is called.
    void decoderReady(const char* name);
    VideoDecoder();

    enum class Options : uint16_t {
        None = 0,
        ToAnnexB = 1,
        InsertCSD = 1 << 1,       // codec specific data. for the 1st packet(or after seek). MFT, CUDA, MediaCodec(optional)
        ParametersChange = 1 << 2, // PSChange. avc3, hev1 chrome media 74d4514
        A53CC = 1 << 3,                 // property "cc"
        DolbyVisionMetadata = 1 << 4,   // property "dovi", "dolbyvision", "rpu". RPU without dvcc: "dvcc_rpu"
        AlphaLayer = 1 << 5,     // extract alpha layer as base layer and decode it. property "alpha": -1 prefer decoder then parser/dual-decoder (default), 0 off, 1 decoder only, 2 parser/dual-decoder only. Turn on for apple is a waste!
        BaseLayer = 1 << 6,      // only base layer for main/base decoder. required by CUDA and MFT
        AttachSEI = 1 << 7,     // attach SEI metadata
        DropForFps = 1 << 8,    // property "drop_fps". For intra-only codecs only (e.g. MJPEG). Records accept time in preprocess(); in frameDecoded(), measures decode latency and queues drops to skip stale packets, avoiding false drops when the pipeline is paused.
        RawMetadata = 1 << 9,   // property "raw": same -1/0/1/2 provider values as alpha/el/gainmap
        GainMap = 1 << 10,      // JPEG HDR gain-map EL; properties "gainmap"/"mpf": same -1/0/1/2 provider values
        DolbyVisionEL = 1 << 11, // Dolby Vision Profile 7 FEL EL; properties "dovi.el"/"el.dovi"/"fel"
        PictureInfo = 1 << 12,  // internal coded picture information (e.g. POC, field information); sampled when configuring the parser
        EL = AlphaLayer | GainMap | DolbyVisionEL, // property "el": same -1/0/1/2 provider values as alpha/gainmap/raw/dovi.el
        Default = A53CC | DolbyVisionMetadata | EL | RawMetadata,
    };

    // depend on codec parameters, codec, backend or os version etc. currently only EL options are processed
/*!
  \brief supportedOptions
  Return the supported options by the decoder. it can be codec, backend, os version, backend version dependent.
*/
    virtual Options supportedOptions() const { return Options::None; }
/*!
  \brief set
  Set the options to be enabled or disabled.
*/
    void set(Options opts, bool on = true);

/*!
  \brief options
  options set by user.
*/
    Options options() const;

/*!
  \brief processed
  Options used and detected by bitstream parser but not decoder implementation(backend): test_flag(processed(), o).
  If an option is enabled and supported by decoder impelemtation: test_flag(options(), o) && !test_flag(processed(), o)
*/
    Options processed() const;
/*!
  \brief preprocess
  preprocess extra data. e.g. convert mp4 to annexb format.
  if InsertCSD is set, the following 1st packet will contain CSD.
*/
    BufferRef preprocess(BufferRef extra);
/*!
  \brief preprocess
  \return packet with the processed buffer and original metadata. A dropped packet has a null buffer; EOS retains its position.
*/
    Packet preprocess(const Packet& pkt);
// call after set(parameters)
    bool hasNALU() const;
    // Called when coded stream parsing reports a new frame size (e.g. SPS change).
    // extra data in parameters() is updated before onParametersChange() is called.
    // Implementations can reconfiguration/restart decoder immediately or defer to a safe point.
    virtual void onParametersChange(const BufferRef& extradata) {}
    void onPropertyChanged(const std::string& key, const std::string& value) override;

    enum class DropOption : uint8_t{
      Auto, // no drop by default, drop non-ref frames when seeking
      None, // no drop except 0 size packets
      NonRef, // drop non-ref frames
      BiDirectional, // drop bidirectional frames
      NonIntra, // drop non-intra frames
      NonKey, // drop non-key frames
      All, // drop all frames
    };

    void set(DropOption opt);
    DropOption dropOption() const;

// Selects how process() prepares data packets. Backends handle EOS separately.
    enum class PreprocessMode : uint8_t {
        Skip,
        DecodeOriginal,
        DecodeProcessed,
    };
    virtual PreprocessMode preprocessMode() const { return PreprocessMode::DecodeProcessed; }
private:
    friend class ICodedStreamParser;
    class EnhancementLayer;
    class Private;
    std::unique_ptr<Private> d;
};

template<> struct is_flag<VideoDecoder::Options> final: std::true_type {};
MDK_NS_END
