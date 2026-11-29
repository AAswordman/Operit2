/*
 * Copyright (c) 2012-2026 WangBin <wbsecg1 at gmail.com>
 * Original code is from QtAV project
 */
#pragma once
#include <algorithm>
#include <bit>
#include <bitset>
#include <cmath>
#include "global.h"
// TODO: use samples instead of frames, AudioFrame is ambiguous. sampleSize/frameSize? samplerate?
MDK_NS_BEGIN
class MDK_API AudioFormat
{
    enum { kSize = 8, kFloat = 1<<(kSize+1), kUnsigned = 1<<(kSize+2), kPlanar = 1<<(kSize+3), kByteOrder = 1<<(kSize+4) };
public:
    /*!
     * \brief The SampleFormat enum
     * s8, u16, u24, s24, u32 are not listed in ffmpeg sample format and have not planar format.
     * pcm_s24le will be decoded as s32-24bit in ffmpeg, it's encoded as 32 bits, but raw sample has 24 bits
     */
    // TODO: endian
    enum SampleFormat : uint16_t {
        Unknown = 0,
        U8 = 1 | kUnsigned,
        S8 = 1,
        U16 = 2 | kUnsigned,
        S16 = 2,
        U24 = 3 | kUnsigned,
        S24 = 3,
        U32 = 4 | kUnsigned,
        S32 = 4,
        S64 = 8,
        F32 = 4 | kFloat,
        F64 = 8 | kFloat,
        U8P = U8 | kPlanar,
        S16P = S16 | kPlanar,
        S32P = S32 | kPlanar,
        S64P = S64 | kPlanar,
        F32P = F32 | kPlanar,
        F64P = F64 | kPlanar
    };
    enum class Channel : int8_t { //WAVEFORMATEXTENSIBLE
        FL,
        FR,
        FC,
        LFE, //Low Frequency Effects. http://www.dolby.com/uploadedFiles/Assets/US/Doc/Professional/38_LFE.pdf
        BL,
        BR,
        FLC,
        FRC,
        BC, // apple: CenterSurround
        SL, //Side Left
        SR,
        TC, //Top Center
        TFL,
        TFC,
        TFR,
        TBL,
        TBC,
        TBR,

        NA = -1 // Silent
    };
    // not a real map now, just an array. map is complicated, the valid elements is undefined even if channel count is fixed.
    class ChannelMap : public std::bitset<64> {
    public:
        using bitset<64>::bitset; // constexpr ctor
        ChannelMap(std::initializer_list<Channel> cs)  {
            for (Channel c : cs)
                set(std::to_underlying(c));
        }
        constexpr operator uint64_t() const { return to_ullong(); }
        constexpr Channel at(size_t i) const { return (*this)[i] ? Channel(i) : Channel::NA;}
    };
    static const ChannelMap Stereo;

    friend constexpr unsigned RawSampleSize(SampleFormat fmt) { return fmt & ((1<<(kSize+1)) - 1); }
    friend constexpr bool IsFloat(SampleFormat fmt) { return !!(fmt & std::to_underlying(kFloat));}
    friend constexpr bool IsPlanar(SampleFormat format) { return !!(format & std::to_underlying(kPlanar));}
    friend constexpr bool IsUnsigned(SampleFormat format) {return !!(format & std::to_underlying(kUnsigned));}
    friend constexpr SampleFormat ToPlanar(SampleFormat fmt) { return IsPlanar(fmt) ? fmt : SampleFormat(fmt|std::to_underlying(kPlanar));}
    friend constexpr SampleFormat ToPacked(SampleFormat fmt) { return IsPlanar(fmt) ? SampleFormat((int)fmt^kPlanar) : fmt;}
    // can not be friend because no AudioFormat member is used as arg
    static constexpr SampleFormat make(int bytesPerRawSample, bool isFloat, bool isUnsigned, bool isPlanar) { return SampleFormat(bytesPerRawSample|(isFloat*kFloat)|(isUnsigned*kUnsigned)|(isPlanar*kPlanar));}
    static std::string toName(SampleFormat fmt);
    static const char* toName(Channel c);
    static std::string toName(const ChannelMap& cm);
    static std::string toStandardName(const ChannelMap& cm);

    constexpr AudioFormat() = default;
    constexpr AudioFormat(SampleFormat fmt, const ChannelMap& cm, int sr) : sfmt_(fmt), cmap_(cm), srate_(sr) {}
    AudioFormat(SampleFormat fmt, int ch, int sr) : sfmt_(fmt), srate_(sr) {
        setChannels(ch);
    }

    constexpr bool operator==(const AudioFormat &a) const { return a.sampleRate() == sampleRate() && a.sampleFormat() == sampleFormat() && a.channelMap() == channelMap();}
    constexpr bool operator!=(const AudioFormat &other) const { return !(*this == other);}

    constexpr bool isValid() const { return sampleRate() > 0 && channels() > 0 && sampleFormat() != SampleFormat::Unknown;}
    constexpr explicit operator bool() const { return isValid(); }

    constexpr bool isFloat() const { return IsFloat(sfmt_); }
    constexpr bool isUnsigned() const { return IsUnsigned(sfmt_); }
    constexpr bool isPlanar() const { return IsPlanar(sfmt_); }
    /*!
     * \brief planeCount
     * \return 1 for packed format, \l channels() for planar format
     */
    constexpr int planeCount() const { return isPlanar() ? channels() : 1; }
    /*!
     * \brief setSampleRate
     * Sets the sample rate to \a samplerate Hertz.
     */
    constexpr AudioFormat& setSampleRate(int value) { srate_ = value; return *this; }
    constexpr int sampleRate() const { return srate_; }

    constexpr AudioFormat& setChannelMap(const ChannelMap& value) {
        cmap_ = value;
        if (channels() == 1)
            setPlanar(false);
        return *this;
    }
    constexpr const ChannelMap& channelMap() const { return cmap_; }
    std::string channelMapName() const { return toName(cmap_);}
    std::string channelMapNameStandard() const { return toStandardName(cmap_);}
    /*!
     * Sets the default layout for given \l channels if channels.
     * If channels >= \enum Channel count, all channels will be filled with silent value Channel::NA
     */
    AudioFormat& setChannels(int value);
    /*!
     * \brief channels
     * For planar format, channel count == plane count. For packed format, plane count is 1
     * \return
     */
    constexpr int channels() const { return (int)cmap_.count(); }

    constexpr AudioFormat& setPlanar(bool value = true) {
        if (isPlanar() != value)
            sfmt_ = value ? ToPlanar(sampleFormat()) : ToPacked(sampleFormat());
        return *this;
    }
    constexpr AudioFormat& setSampleFormat(SampleFormat value) {
        sfmt_ = value;
        if (channels() == 1) // 0 if channel map is not set
            setPlanar(false);
        return *this;
    }
    constexpr SampleFormat sampleFormat() const { return sfmt_; }
    std::string sampleFormatName() const { return toName(sfmt_); }

//    int bytesForDuration(double duration) const { return bytesPerFrame() * framesForDuration(duration); }
    /*!
     * \brief bytesForFrames
     * Returns the number of bytes required for \a frameCount frames (samples for each channel) of this format.
     * \param frameCount
     * \return 0 if format or frameCount is invalid
     * bytes align? 0: samples aligns to 32
     */
    constexpr int bytesForFrames(int frameCount) const {return frameCount * bytesPerFrame();}
    /*!
     * \brief framesForBytes
     * Returns the number of frames represented by \a bytes in this format.
     * Note that some rounding (up) may occur if \a bytes is not an exact multiple of the number of bytes per frame.
     * \return 0 if format or \l bytes is invalid
     */
    constexpr int framesForBytes(int bytes) const {
        const auto s = bytesPerFrame();
        if (s <= 0)
            return 0;
        return (bytes + s - 1)/ s; // 1~ (s-1) bytes is 1 frame
    }
    /*!
     * \brief framesForDuration
     * Returns the number of frames required to represent \a duration seconds in this format.
     * Note that some rounding (up) may occur if \a duration is not an exact fraction of the \l sampleRate().
     * \param duration in second
     * \return 0 if format or duration is invalid
     */
    constexpr int framesForDuration(double duration) const { return int(std::ceil(duration * double(sampleRate()))); }
    /*!
     * \brief durationForBytes
     * Returns the number of seconds represented by \a bytes in this format.
     * \return 0 if format or \l bytes is invalid
     */
    constexpr double durationForBytes(size_t bytes) const { return isValid() ? double(bytes)/double(bytesPerFrame())/double(sampleRate()) : 0;}
    /*!
     * \brief durationForFrames
     * Return the number of seconds represented by \a frameCount frames in this format.
     * \return 0 if format or frameCount is invalid
     */
    constexpr double durationForFrames(int frameCount) const {return sampleRate() > 0 ? double(frameCount)/double(sampleRate()) : 0;}
    /*!
     * \brief bytesPerFrame
     * Returns the number of bytes required to represent one frame (a sample in each channel) in this format.
     * 1 frame = 1 sample with channels.
     * \return 0 if this format is invalid.
     */
    constexpr int bytesPerFrame() const { return bytesPerSample() * channels(); }
    /*!
     * \brief bytesPerSample
     * \return the current sample size value of stored type, in bytes.
     * \note S24 is stored as int32, so it's 4. Use bytesPerRawSample() to get usable size
     */
    constexpr int bytesPerSample() const {
        const auto raw = RawSampleSize(sampleFormat());
        return raw ? int(std::bit_ceil(raw)) : 0;
    }
    constexpr int bytesPerRawSample() const { return RawSampleSize(sampleFormat());}
    constexpr int bitsPerRawSample() const { return bytesPerRawSample()*8;}
    /*!
     * \brief sampleSize
     * The same as bytesPerSample(). \sa bytesPerSample()
     * \return the current sample size value, in bytes.
     */
    constexpr int sampleSize() const { return bytesPerSample();}
    constexpr int rawSampleSize() const { return bytesPerRawSample();}
private:
    SampleFormat sfmt_ = Unknown;
    ChannelMap cmap_;
    int srate_ = 0;
};
MDK_NS_END

MDK_API std::ostream & operator<< (std::ostream &out, const MDK_NS_PREPEND(AudioFormat)& format);
MDK_API std::ostream & operator<< (std::ostream &out, MDK_NS_PREPEND(AudioFormat::SampleFormat) format);
MDK_API std::ostream & operator<< (std::ostream &out, const MDK_NS_PREPEND(AudioFormat::ChannelMap)& map);
