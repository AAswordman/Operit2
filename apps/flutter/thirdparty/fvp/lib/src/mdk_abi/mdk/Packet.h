/*
 * Copyright (c) 2012-2026 WangBin <wbsecg1 at gmail.com>
 * AI participated
 * Original code is from QtAV project
 */
#pragma once
#include "Buffer.h"
#include <cstdint>
#include <limits>
#include <map>

MDK_NS_BEGIN

//TODO: MediaSample
class MDK_API Packet
{
public:
// Metadata type values match the corresponding FFmpeg side-data enum values.
    enum class MetadataType : int {
        NewExtradata = 1, // AV_PKT_DATA_NEW_EXTRADATA
        MatroskaBlockAdditional = 15, // AV_PKT_DATA_MATROSKA_BLOCKADDITIONAL
        // Compat fallback: EL decoder config once on a BL packet (ELRepackFilter). Prefer VideoCodecParameters.el->extra.
        // Value matches AV_PKT_DATA_HEVC_CONF (hvcE / Matroska BlockAdditionMapping).
        EnhancementLayerExtradata = 42,
        DolbyVisionELExtradata = EnhancementLayerExtradata,
        EnhancementLayer = 100,
        GainMapMetadata = 101,
    };

    enum Position : int64_t {
        End = INT64_MAX, // numeric_limits is not constexpr in vc
        Drain = End - 1, // a flush packet pts > 0 means to drop frames until pts in decoder, used by accurate seek in packet cache
        Flush = INT64_MIN, // a flush packet pts > 0 means to drop frames until pts in decoder, used by accurate seek
    };

    static Packet make(Position pos) {
        Packet pkt;
        pkt.position = pos;
        return pkt;
    }

    bool isEnd() const { return position == Position::End; }
    bool isFlush() const { return position == Position::Flush; }
    bool isDrain() const { return position == Position::Drain; }
    inline bool isValid() const;
    explicit operator bool() const { return isValid(); }

    MediaType type = MediaType::Unknown;
    bool hasKeyFrame = false;
    bool discard = false; // AV_PKT_FLAG_DISCARD: decode for decoder state, do not present
    BufferRef buffer;
    // time unit is s.
    double pts = TimestampInvalid, duration = -1;
    double dts = TimestampInvalid; // TODO: remove?
    int64_t position = -1; // position in source file byte stream
    int stream = -1;
    std::map<MetadataType, BufferRef> metadata; // FFmpeg side-data values
};

bool Packet::isValid() const
{
    return buffer && buffer->size();
}

/*!
 * \brief The PacketFilter class
 * Usage: packet inspector, remuxing, pre-process raw stream packet, dolby multi-stream repack
 */
class MDK_API MDK_NOVTBL PacketFilter {
public:
    virtual ~PacketFilter() = default;
    virtual bool process(Packet& pkt, bool fromCache = false) = 0;
    // Discard packets buffered internally and reset state at a stream boundary. The default is a no-op.
    virtual void flush() {}
    // Release packets buffered internally through take() and reset state at a stream boundary.
    // The default follows flush() because there is nothing to drain.
    virtual void drain() { flush(); }
    // return packets available to take before take()
    virtual int take(Packet* pkt) = 0;
};
MDK_NS_END
