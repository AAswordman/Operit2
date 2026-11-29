/*
 * Copyright (c) 2016-2026 WangBin <wbsecg1 at gmail.com>
 * AI participated
 * Original code is from QtAV project
 */
#pragma once
#include "AudioFormat.h"
#include "Buffer.h"
#include <functional>
#include <vector>
// TODO: nativeBuffer() for S/PDIF and encoded data
MDK_NS_BEGIN
class AudioProcessor;
class MDK_API AudioFrame
{
public:
    using Format = AudioFormat;

    AudioFrame();
    // copy data into frame
    AudioFrame(const AudioFormat& fmt);
    // allocate size bytes, if data is not null, copy to from data
    AudioFrame(const AudioFormat& fmt, size_t size, const uint8_t* data = nullptr); //guess default linesize0/ bytes_per_sample
    AudioFrame(const AudioFormat& fmt, int samplesPerChannel);
    ~AudioFrame();

    // DO NOT access a moved-from frame until it has been assigned a new frame.
    AudioFrame(const AudioFrame&) = default;
    AudioFrame& operator=(const AudioFrame&) = default;
    AudioFrame(AudioFrame&&) noexcept = default;
    AudioFrame& operator=(AudioFrame&&) noexcept = default;

    const AudioFormat& format() const;
    //AudioFormat& format(); // avoid unexcepted detach
    bool isValid() const;
    explicit operator bool() const { return isValid();}

    AudioFrame& setSamplesPerChannel(int samples); // frame
    int samplesPerChannel() const;
    int samples() const { return samplesPerChannel()*format().channels();}
    int validSize() const {return format().bytesForFrames(samplesPerChannel());}
    //int paddedBytes(int plane = -1) {return buffer(plane)->size() - format().bytesForFrames(samplesPerChannel());}
    /*!
     * \brief to
     * \return self if fmt is the same as current frame
     * if no data, simply return an empty frame with target fmt
     * TODO: AudioProcessor**
     */
    AudioFrame to(const AudioFormat& fmt, AudioProcessor* ap = nullptr) const;
    /*!
     * \brief duration
     * \return number of seconds represented by current frame
     */
    double duration() const;
    /*!
     * \brief buffer
     * \return The buffer contains audio samples at the given plane.
     * \note buffer(plane)->size() may be larger than usable data for performance reasons.
     * Usable data size for each plane are the same: format().bytesPerSample()*samplesPerChannel().
     * Total usable data size is format().bytesForFrames(samplesPerChannel())
     */
    BufferRef buffer(int plane = 0) const;
    /*!
     * \brief addBuffer
     * Add buffer of nth plane. Takes the ownership. The old buffer will be released.
     * \param plane <0: fill to the 1st empty buffer plane.
     * \return false if plane is out of range
     */
    bool addBuffer(const BufferRef& buf, int plane = -1);
/*!
  \brief addBuffer
  Add an external buffer to nth plane, store external buffer data ptr. The old buffer will be released
  \param data external buffer data ptr
  \param size size of data. if =0, it's the size of current format at this plane without padding
  \param buf external buffer ptr. user should ensure the buffer is alive before frame is destroyed
  \param bufDeleter to delete buf when frame is destroyed
  \param plane buffer plane, or the 1st empty buffer plane if < 0.
  If both buf and bufDeleter are null, data is copied
 */
    bool addBuffer(const uint8_t* data, size_t size, int plane = -1, void* buf = nullptr, void (*bufDeleter)(void** pBuf) = nullptr);

/*!
   \brief setBuffers
   Add buffers with data copied from given source. a single contiguous memory for all planes is always allocated.
   If data is not null, data is copied to allocated memory.
   \param data array of source data planes, array size MUST >= plane count of format if not null. Can be null and allocate memory without copying.
   \param bytesPerPlane if 0, compute from format
   NOTE: data[i] will be filled with allocated plane address if necessary(data != null).
   If data[0] != null but data[i] == null, assume copying from contiguous source data.
 */
    void setBuffers(uint8_t const** const data, int bytesPerPlane = 0);

    AudioFrame& setTimestamp(double t);
    double timestamp() const;

    //void detach();
/*!
  \brief onDestroy
  \param cb callback to be invoked before destroying current buffers
 */
    AudioFrame& onDestroy(std::function<void()>&& cb);
private:
    class Private;
    std::shared_ptr<Private> d;
};

MDK_NS_END
