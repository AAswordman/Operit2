"""Continuous XComposite desktop/window capture with native GPU H.264 encoding."""
from collections import deque
import json
import struct
import sys
import threading
import time
import uuid

import gi
gi.require_version("Gst", "1.0")
gi.require_version("GstVideo", "1.0")
from gi.repository import Gst, GstVideo
from window_surface import X11, WindowSurface


class DeviceVideo:
    """Owns exact native capture, bounded raw/encoded queues and one hardware codec."""

    def __init__(self, parameters):
        """Selects an installed GPU codec explicitly and allocates its continuous pipeline."""
        Gst.init(None)
        self.id = str(uuid.uuid4())
        self.connection = X11()
        self.surface = None
        target = parameters.get("target_window_id")
        if target is not None and not target.startswith("display:"):
            from ui_automation import selected_surface
            _, _, window = selected_surface(target)
            rect = window.queryComponent().getExtents(0)
            self.surface = WindowSurface(self.connection, window.get_process_id(), (rect.x, rect.y, rect.width, rect.height))
            _, _, self.source_width, self.source_height = self.connection.geometry(self.surface.window)
        else:
            self.desktop = self.connection.display_frame(None if target is None else target[8:])
            self.source_width, self.source_height = self.desktop.width, self.desktop.height
        config = parameters["config"]
        self.width = min(self.source_width, config["maxWidth"]) & ~1
        self.height = max(2, int(self.source_height * self.width / self.source_width) & ~1)
        self.fps, self.bitrate = config["fps"], config["bitrateKbps"]
        codecs = [name for name in ("vah264enc", "nvh264enc") if Gst.ElementFactory.find(name) is not None]
        if not codecs:
            raise RuntimeError("Install a working GStreamer VA or NVCodec hardware H.264 encoder and its GPU driver")
        self.encoder_name = codecs[0]
        conversion, encoder = {
            "vah264enc": ("vapostproc", "vah264enc b-frames=0 key-int-max=60 bitrate={bitrate}"),
            "nvh264enc": ("cudaupload ! cudaconvertscale", "nvh264enc bframes=0 zerolatency=true gop-size=60 bitrate={bitrate}"),
        }[self.encoder_name]
        memory = {"vah264enc": "VAMemory", "nvh264enc": "CUDAMemory"}[self.encoder_name]
        self.pipeline = Gst.parse_launch(
            "appsrc name=source is-live=true format=time block=true max-buffers=1 "
            f"caps=video/x-raw,format=BGRx,width={self.source_width},height={self.source_height},framerate=0/1 "
            f"! {conversion} ! video/x-raw(memory:{memory}),format=NV12,width={self.width},height={self.height} "
            f"! {encoder.format(bitrate=self.bitrate)} name=encoder ! h264parse config-interval=-1 "
            "! video/x-h264,stream-format=byte-stream,alignment=au "
            "! appsink name=sink emit-signals=true sync=false max-buffers=3 drop=false")
        self.source = self.pipeline.get_by_name("source")
        self.encoder = self.pipeline.get_by_name("encoder")
        self.pipeline.get_by_name("sink").connect("new-sample", self.encoded)
        self.lock = threading.Condition()
        self.output = deque()
        self.bytes = self.sequence = 0
        self.paused = True
        self.pending = 0
        self.need_key = False
        self.epoch = 1
        self.waiting_key = True
        self.failure = None
        self.stop = threading.Event()
        self.last_read = time.monotonic()
        result = self.pipeline.set_state(Gst.State.PLAYING)
        if result == Gst.StateChangeReturn.FAILURE:
            self.pipeline.set_state(Gst.State.NULL)
            raise RuntimeError("The selected GPU could not start hardware video encoding")
        self.worker = threading.Thread(target=self.capture, daemon=True)
        self.worker.start()

    def description(self):
        """Reports the negotiated codec and native input coordinate space."""
        return dict(sessionId=self.id, codec="h264", encoder=self.encoder_name, cursorMode="none", width=self.width, height=self.height,
                    sourceWidth=self.source_width, sourceHeight=self.source_height)

    def force_key(self):
        """Requests a native IDR including configuration after any dependency reset."""
        event = GstVideo.video_event_new_upstream_force_key_unit(Gst.CLOCK_TIME_NONE, True, 0)
        if not self.encoder.get_static_pad("src").send_event(event):
            raise RuntimeError("The hardware encoder rejected the key-frame request")

    def encoded(self, sink):
        """Retains complete access units and discards dependent video only after requesting an IDR."""
        sample = sink.emit("pull-sample")
        if sample is None:
            return Gst.FlowReturn.EOS
        buffer = sample.get_buffer()
        data = buffer.extract_dup(0, buffer.get_size())
        key = not buffer.has_flags(Gst.BufferFlags.DELTA_UNIT)
        with self.lock:
            self.pending -= 1
            if len(self.output) >= 3 or self.bytes + len(data) > 8 * 1024 * 1024:
                self.output.clear(); self.bytes = 0; self.waiting_key = True; self.epoch += 1
                # Post codec work outside its streaming callback.
                self.need_key = True
            if self.waiting_key and not key:
                return Gst.FlowReturn.OK
            self.waiting_key = False
            self.sequence += 1; self.bytes += len(data)
            self.output.append(dict(data=data, ptsUs=buffer.pts // 1000,
                                    sequence=self.sequence, keyFrame=key, queuedAt=time.monotonic()))
            self.lock.notify_all()
        return Gst.FlowReturn.OK

    def capture(self):
        """Reads exact XComposite pixels without PNG/JPEG work and uploads once into GPU conversion."""
        start = time.monotonic_ns()
        try:
            while not self.stop.is_set():
                if time.monotonic() - self.last_read > 15:
                    raise RuntimeError("Video reader lease expired")
                message = self.pipeline.get_bus().pop_filtered(Gst.MessageType.ERROR)
                if message is not None:
                    error, detail = message.parse_error()
                    raise RuntimeError(f"{error}: {detail}")
                if self.need_key:
                    self.need_key = False; self.force_key()
                with self.lock:
                    if self.paused or len(self.output) + self.pending >= 3:
                        self.lock.wait(timeout=1)
                        continue
                    self.pending += 1
                before = time.monotonic()
                if self.surface is not None:
                    image = self.surface.frame()
                else:
                    image = self.connection.image(self.connection.root, self.source_width, self.source_height,
                                                  self.connection.root, self.desktop.x, self.desktop.y)
                if image.get_width() != self.source_width or image.get_height() != self.source_height:
                    raise RuntimeError("Surface geometry changed; reopen the video session")
                image.flush()
                data = bytes(image.get_data())
                if image.get_stride() != self.source_width * 4:
                    raise RuntimeError("The native XComposite surface has an unsupported pixel stride")
                buffer = Gst.Buffer.new_wrapped(data)
                buffer.pts = time.monotonic_ns() - start
                buffer.duration = Gst.SECOND // self.fps
                if self.source.emit("push-buffer", buffer) != Gst.FlowReturn.OK:
                    raise RuntimeError("The hardware video pipeline rejected its capture surface")
                self.stop.wait(max(0, 1 / self.fps - (time.monotonic() - before)))
        except Exception as error:
            with self.lock:
                self.failure = str(error); self.lock.notify_all()
        finally:
            self.pipeline.set_state(Gst.State.NULL)
            if self.surface is not None: self.surface.close()
            self.connection.close()

    def update(self, feedback):
        """Applies independent feedback without waiting for encoded output."""
        self.last_read = time.monotonic()
        if feedback["bitrateKbps"] != self.bitrate:
            self.encoder.set_property("bitrate", feedback["bitrateKbps"]); self.bitrate = feedback["bitrateKbps"]
        self.fps = feedback["fps"]
        with self.lock:
            self.paused = feedback["paused"]
            self.lock.notify_all()
        if feedback["requestKeyFrame"]: self.need_key = True
        if feedback["discardPending"]:
            with self.lock:
                self.output.clear(); self.bytes = 0; self.epoch += 1
                self.waiting_key = True; self.need_key = True

    def next(self):
        """Waits on encoder notifications and drains a complete bounded prediction chain."""
        with self.lock:
            while self.failure is None and not self.stop.is_set():
                if self.output:
                    if time.monotonic() - self.output[0]["queuedAt"] <= 0.2: break
                    self.output.clear(); self.bytes = 0; self.waiting_key = True; self.need_key = True; self.epoch += 1
                    self.lock.notify_all()
                self.lock.wait()
            if self.failure is not None: raise RuntimeError(self.failure)
            packets = [self.output.popleft()] if self.output else []
            self.bytes -= sum(len(packet["data"]) for packet in packets)
            self.lock.notify_all()
            return dict(packets=packets, sourceWidth=self.source_width, sourceHeight=self.source_height,
                        epoch=self.epoch, thermalStatus=0)

    def close(self):
        """Stops native work before releasing the pipeline and its exact X11 capture ownership."""
        self.stop.set()
        with self.lock: self.lock.notify_all()
        self.worker.join(timeout=5)
        if self.worker.is_alive(): raise RuntimeError("The hardware video worker did not stop")


def write_control(output, reply):
    """Frames small control metadata separately from compressed video payloads."""
    data = json.dumps(reply).encode("utf-8")
    output.write(struct.pack("<4sII", b"ODV2", 0, len(data)))
    output.write(data)
    output.flush()


def write_batch(output, batch):
    """Writes retained encoder bytes directly without assembling or text-encoding a batch payload."""
    packets = batch["packets"]
    length = 24 + sum(24 + len(packet["data"]) for packet in packets)
    output.write(struct.pack("<4sII", b"ODV2", 1, length))
    output.write(struct.pack("<IIQII", batch["sourceWidth"], batch["sourceHeight"],
                             batch["epoch"], batch["thermalStatus"], len(packets)))
    for packet in packets:
        data = packet["data"]
        output.write(struct.pack("<QQII", packet["sequence"], packet["ptsUs"], int(packet["keyFrame"]), len(data)))
        output.write(data)
    output.flush()


def push_output(video):
    """Pushes encoder notifications on a dedicated pipe writer, leaving stdin controls independent."""
    try:
        while not video.stop.is_set():
            batch = video.next()
            if video.stop.is_set(): break
            write_batch(sys.stdout.buffer, batch)
    except Exception as error:
        write_control(sys.stdout.buffer, dict(error=str(error)))


def main():
    """Opens once, starts unsolicited binary output, and accepts independent feedback commands."""
    video = None
    started = False
    try:
        for line in sys.stdin:
            try:
                request = json.loads(line); operation = request["operation"]; parameters = request["parameters"]
                if operation == "video_worker": continue
                if operation == "open_surface_video":
                    if video is not None: raise RuntimeError("Video is already open")
                    video = DeviceVideo(parameters)
                    write_control(sys.stdout.buffer, dict(result=video.description()))
                elif operation == "start_surface_video":
                    if video is None or started or parameters["session_id"] != video.id: raise RuntimeError("Invalid video subscription")
                    started = True
                    threading.Thread(target=push_output, args=(video,), daemon=True).start()
                elif operation == "update_surface_video":
                    if video is None or parameters["session_id"] != video.id: raise RuntimeError("Unknown video session")
                    video.update(parameters["feedback"])
                else: raise RuntimeError("Unknown native video operation")
            except Exception as error:
                if started:
                    with video.lock: video.failure = str(error); video.lock.notify_all()
                    break
                write_control(sys.stdout.buffer, dict(error=str(error)))
                break
    finally:
        if video is not None: video.close()


if __name__ == "__main__":
    main()
