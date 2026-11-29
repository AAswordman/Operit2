/*
 * Copyright (c) 2016-2026 WangBin <wbsecg1 at gmail.com>
 * Original code is from QtAV project (VideoFrameExtractor/FrameReader)
 */
#pragma once
#include <functional>
#include <set>
#include "VideoFrame.h"
#include "AudioFrame.h"
#include "Property.h"

MDK_NS_BEGIN
class MediaInfo;
class MediaIO;
class PacketIO;
/*!
  \brief The FrameReader class
  auto fr(FrameReader::create());
  fr->setMedia(...);
  fr->setActiveTracks(MediaType::Video, {0});
  ...
  fr->start();
  AudioFrame a;
  while (fr->take(&a) > 0) {
     if (!a.format()) // EOF/EOS, timestamp() is TimestampEOS. otherwise timestamp <= 0, e.g. an error occurs
         break;
     if (!a.buffer(0)) // AOT frame
         continue;
     ...
  }
 */
// TODO: property API for aot_rendering etc
// property: "avformat.xxx" for ffmpeg demuxer, "avio.xxx" for ffmpeg io. "avcodec.xx" for ffmpeg decoder
class MDK_API MDK_NOVTBL FrameReader : public Property
{
public:
    enum class Options { // TODO: move to global.h and used by internal classes
        BoostFrame0 = 1 << 1, // deliver the 1st frame as soon as possible. It can be changed in OpenCallback. next media of gapless playback requires this to be disabled
        BoostFrameSeek = 1 << 2, // deliver the 1st frame after see as soon as possible
        ContinueAtEnd = 1 << 3, // continue decode loop and demux loop when EOS frame is decoded, only stop() can stop these loops
        KeyFramesOnly = 1 << 5, // Decode only key frames
        Default = BoostFrame0|BoostFrameSeek,
    };
    /*!
       \brief OpenCallback
       This is called when start() loaded(from position 0), 1st frame decoded(from position > 0) failed to load(or demux/decode if from position > 0) the media. If load failed, all threads exit immediately.
       \param info media info of the opened media. Null if failed to open.
       \param position the actual position (timestamp) when loaded from the given position in start(). <0 if open/seek error.
       \param boost_1st_frame set by user in the callback. set to true/false to turn on/off Options::BoostFrame0
       \return false to force FrameReader exit from start() immediately when media is loaded(application: get media info), true to continue.
       example: always return false can be used as media information reader
     */
    using OpenCallback = std::function<bool(const MediaInfo* info, int64_t position, bool* boost_1st_frame)>;
    using StateChangeCallback = std::function<void(State)>;

/*!
  \brief registerOnce
  register a new FrameReader
  \param name FrameReader identifier
  \param creator return an instance
  \param mediaTypeUrlPatterns array of support url patterns, array index is MediaType value, i.e. [videoUrlPatterns, audioUrlPatterns]. if empty, treat name as url suffix.
  url pattern ".suffixName" is suffix
  TODO: mediaTypeUrlPatterns vector<string>, string can be regexp
*/
    static bool registerOnce(const char* name, std::function<FrameReader*()>&& creator, const std::vector<std::vector<const char*>>& mediaTypeUrlPatterns = {});
    static const std::vector<std::string>& registered();
/*!
  \brief supportedBy
  check if url matches mediaTypeUrlPatterns of a reader.
  last registered plugin is preferred.
  \param type if Unknown, the name registerOnce() without mediaTypeUrlPatterns matches url will supported, or supportedBy(Video) will be returned. Otherwise, strictly check given type
*/
    static const char* supportedBy(const std::string& url, MediaType type = MediaType::Unknown);
    /*!
     * \brief Ptr
     * unique_ptr object returned by create(). FrameReader is automatically stopped before destroyed
     */
    using Ptr = std::unique_ptr<FrameReader, std::function<void(FrameReader*)>>;
/*!
    \brief isSupported
    \return true if url is always supported by any registered FrameReader. false if unknown or not supported
*/
    virtual bool isSupported(const char* url, MediaType type = MediaType::Unknown) const;
/*!
  \brief create
  \param name implementation name. all supported names are registered(). if null, find the one isSupported(url) returns true
  \param url to check isSupported(url). no check if null
 */
    static Ptr create(const char* name = nullptr, const char* url = nullptr);

    FrameReader(const FrameReader&) = delete;
    FrameReader& operator=(const FrameReader&) = delete;
    virtual ~FrameReader(); // unload media, wait for media completely stopped, and release resources
    virtual const char* name() const = 0;

    void setOptions(Options value, bool on = true);
    Options options() const;
    /*!
     * \brief setMedia
     * Read frames from url
     */
    void setMedia(const std::string& url);
    const std::string& url() const;
    /*!
     * \brief setMedia
     * Read stream by user provided MediaIO. Does not take the ownership
     */
    void setMedia(MediaIO* io);
    /*!
     * \brief setMedia
     * Demux by user provided PacketIO. Does not take the ownership
     */
    void setMedia(PacketIO* pio);

    bool hasMedia() const;
    /*!
     * \brief setActiveTracks
     * Set the track numbers to be decoded. Track number is 0, 1, 2, ... Call it before open()
     * Track count can be retrieved when media is loaded (mediaStatus()&MediaStatus::Loaded).
     * Invalid track numbers will be ignored. (e.g. set tracks before start)
     * TODO: all tracks are active by default, {-1}
     */
    void setActiveTracks(MediaType type, const std::set<int>& value); // index
    void setActiveTrack(MediaType type, int track, bool value = true);
    //void setActiveTracks(const std::vector<int>& value); //TODO: stream number
    const std::set<int>& activeTracks(MediaType type) const;
    //const std::vector<int>& activeTracks() const;

/*!
  \brief setDecoders
  Video/Audio decoder priority. Not necessary for custom FrameReader.
  \param names decoder names with or without properties. unregistered names will be rejected. FrameReader implementation name (never use 'default') is also allowed, e.g. BRAW.
  TODO: per track decoder priority?
 */
    void setDecoders(MediaType type, const std::vector<std::string>& names);
    std::vector<std::string> decoders(MediaType type);
    // codec options, format options
    /*!
     * \brief state
     * start(), stop() and pause() will request to change the state to Running, State::Stopped and Paused, but the state() may
     * change later when the state is really changed because the actions are async.
     * \return current state
     */
    State state() const;
    /*!
     * \brief onStateChanged
     * Add a callback to be invoked when State is changed
     * \param cb null to clear callbacks
     */
    void onStateChanged(const StateChangeCallback& cb);
    /*!
     * \brief waitFor
     * Block current thread if current state is not excepted value.
     * If called before start() and media is failed to load, returns true immediately(TODO: return false)
     * \param value state expected to wait
     * \param timeout milliseconds. < 0 means wait forever
     * \return false if the state is not expected state when time is out. true otherwise
     */
    virtual bool waitFor(State value, long timeout = -1);
    MediaStatus mediaStatus() const;
    /*!
     * \brief onMediaStatusChanged
     * Add a callback to be invoked when MediaStatus is changed
     * \param cb null to clear callbacks
     * e.g. pause, seek to 0 when got eof(not read error)
     * TODO: invoke callback before value change, so can get old value via mediaStatus() in callback
     */
    FrameReader& onMediaStatusChanged(const MediaStatusCallback& cb, CallbackToken* token = nullptr);

    // negative value means timeout is inf.
    virtual void setTimeout(int64_t value, TimeoutCallback cb = nullptr) = 0; // TODO: const &

// reading from the ptr is not always safe
    const MediaInfo* mediaInfo() const;
    // thread safe. copy MediaInfo to info. return false if no streams
    bool get(MediaInfo* info) const;
    /*!
     * \brief start
     * Open the media (url, io, packet reader). If media is open, mediaStatus()&MediaStatus::Loaded is true.
     * Callback \l cb will be called with a valid MediaInfo ptr when succeed to open at from position or null failed to open.
     * If media is succeed to open but failed to set initial position, return false immediately. (TODO: controlled by callback?)
     * If start failed, an invalid frame will be queued indicating EOF/EOS. Thus user will not be blocked by take() forever.
     * \param from million seconds relative to the media start position
      \param cb if from > 0, same as callback of seek(), called after the first frame is decoded or load/seek/decode error. If from == 0, called when media is loaded and mediaInfo is ready or load error.
     * \return false if media is not supported, SYNC mode open error, already opened or set to initial position \l ms error (.e.g not seekable, invalid position)
     * , or requested state is Running, i.e. already called start() but no stop()/pause() is called.
     */
    bool start(int64_t from = 0LL, const OpenCallback& cb = nullptr, SeekFlag flag = SeekFlag::FromStart);
    /*!
      \brief start
      Media duration must be valid. Otherwise it's undefined now (TODO: return false or ignore?)
      The first frame will be decoded and queued or sent to callback ASAP.
      Call pause(true) in OpenCallback to preload a media.
      Wait until previous media is stopped completely if neccesarry.
      SeekFlag is SeekFlag::Defalut because percent is not accurate.
      \param percent [0,1), and will be clamped to [0,1) if out of range
      \return false if media is not supported, open error or set to initial position \l from_percent error
     */
    bool start(float from_percent, const OpenCallback& cb = nullptr, SeekFlag flag = SeekFlag::Default);
/*!
  \brief load
  load the media and start to decode/read frames. current mediaStatus() has MediaStatus::Loading
  If return true, MUST call changed(const MediaInfo&) before changing MediaStatus::Loading to another (Loaded if succeeded or Unloaded if failed)
  \return false if error ocurrs
 */
    virtual bool load() = 0;
    /*!
     * \brief unload
     * Unload the media. Unlike stop, the buffered packets will still be processed.
     * \return false if it was not loaded
     */
    virtual bool unload() = 0;
    /*!
     * \brief stop
     * Request to stop all threads and release resources and returns immediately.
     * Media will be unloaded immediately. The buffered packets will be discarded.
     */
    virtual void stop();
/*!
  \brief pause
  \return false requested does not change
 */
    virtual bool pause(bool value = true);
    /*!
     * \brief seek
     * An invalid frame only contains valid timestamp will send to each callback registered by onRead(), or queued.
  \param cb if succeeded, callback is called when stream seek finished and after the 1st frame decoded or decode error(e.g. video tracks disabled), callback parameter ret(>=0) is the timestamp of the 1st frame(video if exists) after seek.
  If failed, ret is a SeekError: Failed(-1), Cancelled(-2), Unloaded(-3), OutOfRange(-4), DecodeLoopExit(-5), NotReady(-6), NoDecoder(-7), EosReached(-8).
     * \return false if not open, or not seekable
     */
    bool seek(int64_t msec, SeekFlag flag = SeekFlag::Default, const std::function<void(int64_t/*ret*/)>& cb = nullptr);
    /*!
     * \brief take
     * Take an buffered (decoded and filtered) audio frame. May block current thread if no frame is ready. If decoding thread for the stream
     * is not running, no block even if no more frames, which means all frames are decoded and taken by user.
     * If getAudioFrameCallback returns true, no frame will be buffered.
     * Implementation may not need additional frame queue, e.g. receive frame from AVCodecContext, so take() is virtual
     * \param frame Output frame. Pass null to get available frames.
     * \param track track number of frame. -1: failed to load media and track is unknown, frame is invalid(EOF), the frame applies for all tracks
     * \return decoded frames before take
     */
    virtual int take(AudioFrame* frame, int* track = nullptr);
    virtual int take(VideoFrame* frame, int* track = nullptr);
    void setRange(int64_t start, int64_t end = 0);
    std::pair<int64_t, int64_t> range() const;

    void setLoop(int count);
/*
  \brief onLoop
  add/remove a callback which will be invoked right before a new A-B loop
  \param cb callback with current loop count elapsed
  TODO: no need to return self for Ptr
 */
    FrameReader& onLoop(const std::function<void(int)>& cb, CallbackToken* token = nullptr);
    /*!
     * \brief setBufferFrames
     * Maximum frames can be buffered. Reader thread will be blocked if no more frames can be buffered (one of a/v/s)
     * \code sync style thumbnail generator
     * fr->setActiveTracks(MediaType::Video, {0});
     * fr->setBufferFrames(MediaType::Video, 1); // must before open
     * fr->start();
     * fr->take(&v);
     * fr->stop();
     * \endcode
     * \code async style thumbnail generator
     * // setBufferFrames(MediaType::Video, any value)
     * fr->onRead<VideoFrame>([&](const auto& v, int){
     *     if (v) {
     *        ...
     *        fr->stop();
     *     }
     *     return true;
     * });
     * \endcode
     * \param value <=0: infinity, can result in memory leak if no take() is called
     */
    void setBufferFrames(MediaType type, int max = -1);
    int bufferFrames(MediaType type) const;

    virtual std::vector<TimeRange> bufferedTimeRanges() const { return {}; };
    /*!
     * \brief buffered
     * get buffered packets' duration, total bytes and buffering progress percent. *percent <= 1.0
     * \return buffered packets' duration(min of each queue)
     */
    virtual int64_t buffered(int64_t* bytes = nullptr, float* percent = nullptr) const = 0;
/*!
  \brief bufferRange
  set duration range of buffered data.
  \param minMs default 1000. wait for buffered duration >= minMs when before popping a packet from to decode
    If minMs < 0, then minMs, maxMs and drop will be reset to the default value
  \param maxMs default 4000. max buffered duration. -1: same as INT64_MAX
  drop = true: drop old non-key frame packets to reduce buffered duration until < maxMs.
  drop = false: wait for buffered duration < maxMs before pushing packets

  For realtime streams like(rtp, rtsp, rtmp, sdp etc.), the default range is [0, INT64_MAX, true].
  Usually you don't need to call this api. This api can be used for low latency live videos, for example setBufferRange(0, 1000, true) will decode as soon as possible when media data received, also it ensures the max delay of rendered video is 1s, and no accumulated delay.
 */
    void setBufferRange(int64_t minMs, int64_t maxMs, bool drop = false);
    std::pair<int64_t,int64_t> bufferRange(bool* drop = nullptr) const;
/*!
  \brief onRead
  Packet or Frame callback.
  Frame server mode: async
  Call it before start(). The callback is called from individual threads associated with tracks
  frame sequence:
  - invalid frame with valid format and timestamp: after decoding the 1st frame or the 1st frame after seek, but before delivering that frame
  - decoded frames
  - invalid frame with timestamp -1: before decoding the 1st frame after seek
  - invalid frame with TimestampEOS: finish decoding. stop by user or EOF
  \param cb null/return false: decoded/filtered frame will be buffered and use take() to get it. return true: frame is not buffered
 */
    template<class Sample> // Sample is Frame(uncompressed sample) or Packet(compressed sample)
    using ReadCallback = std::function<bool(const Sample&, int track)>;
    template<class Sample>
    void onRead(ReadCallback<Sample>&& cb = nullptr);

    FrameReader& onEvent(const MediaEventListener& cb, CallbackToken* token = nullptr);

  /*!
  \brief onDrop
  Called when a packet is dropped. Drop reason can be seeking or drop option set by user
  \param cb callback function. parameter is the timestamp of the dropped packet and track number.
*/
    using DropCallback = std::function<void(double timestamp, int track)>;
    FrameReader&  onDrop(DropCallback&& cb, CallbackToken* token = nullptr);

    /*
      \brief record
      Start to record or stop recording current media by remuxing packets read. If not Running/Loaded, the task is scheduled
      Will stop automatically if error occurred when recording
      \param url destination. null or the same value as recording one to stop recording
      \param format forced format if unable to guess from url suffix
      \return false if not implemented or failed to start. if not loaded, recorder will start later when loaded
     */
    virtual bool record(const char* /*url*/ = nullptr, const char* /*format*/ = nullptr) {return false;}
// callbacks: move main callbacks from other to this, e.g. state and media status callbacks should be in only 1 FrameReader even if using multiple FrameReader objects for different tracks
    void copyParameters(FrameReader* other, bool callbacks); // internal use only
protected:
    FrameReader();
    /*!
     * \brief deactivate
     * Called when setActiveTrack(s) You can stop thread of track here.
     */
    virtual void deactivate(MediaType type, int track) {}
    virtual void activate(MediaType type, int track) {}
    virtual bool shouldPause(MediaType type, int track) const;
    // must call seekComplete() later if returns true
    virtual bool seekTo(int64_t msec, SeekFlag flag, int id) = 0;
    virtual void loopBegin(MediaType type, int track) {} // new loop begins
    virtual void loopEnd(MediaType type, int track) {} // max loop count reached, finish looping

/********** protected functions used by implementer internally **********/
    void changed(const MediaInfo& info);
    // TODO: changed(MediaStatus), changed(const MediaInfo&)
/*!
  \brief frameAvailable
  called by implementation when a new frame in track produced.
  will apply metadata and set frame duration if necessary
  \param frame can be
    - a valid frame
    - an invalid frame
      - valid format && valid timestamp: seek finish before 1st frame
      - invalid format && TimestampEOS:  EOS frame
      - invalid format && timestamp == 0: decoder open error. may clear renderer. also send by MediaControl if stop() requested
      - invalid format && timestamp == -1: seeking before decoder flush. may need to clear buffered frames in renderer if frames are not ref counted
  \return true if frame is accepted. false if not, e.g. out of loop range and begin a new loop
  TODO: new api before frame decoded to try loop
*/
    template<class Frame>
    bool frameAvailable(Frame& frame, int track = 0) const;
/*!
  \return false if any callback returns false
*/
    bool update(MediaStatus value) noexcept;
/*!
  \brief update
  Call it when state is really changed. setState() does not call this because it only mark a new state but the change has not happened
  \param now state can be set immedately w/o delay. async reader may call with false in user request, and call with true in real state change, and then waitFor() will return
  \return false if same state
 */
    bool update(State value, bool now = true) noexcept;
    void seekComplete(int64_t pos, int id); // TODO: MediaType + track?
    /*!
     * \brief updateBufferingProgress
     * Will invoke onMediaStatusChanged callbacks.
     * \param progress 0~100
     */
    void updateBufferingProgress(int progress);
    void dispatchEvent(const MediaEvent& e) const;
protected:
    class Private;
    std::unique_ptr<Private> d;
private:
    virtual void updateDecoder(MediaType) {} // may be override by user, thus not MDK_LOCAL
};
template<> struct is_flag<FrameReader::Options> final: std::true_type {};
MDK_NS_END
