package app.operit;

import java.net.ServerSocket;
import java.net.Socket;
import java.util.ArrayList;
import java.util.List;

/** Accepts connections and never answers, emulating an unreachable analytics script. */
final class HungSubresource implements AutoCloseable {
  final ServerSocket server;
  final List<Socket> held = new ArrayList<>();
  volatile boolean closed;

  HungSubresource() throws Exception {
    server = new ServerSocket(0);
    Thread worker = new Thread(() -> {
      while (!closed) {
        try {
          Socket client = server.accept();
          synchronized (held) { held.add(client); }
        } catch (Exception error) { return; }
      }
    }, "hung-subresource");
    worker.setDaemon(true);
    worker.start();
  }

  String url() { return "http://127.0.0.1:" + server.getLocalPort() + "/hang.js"; }

  @Override public void close() throws Exception {
    closed = true;
    server.close();
    synchronized (held) {
      for (Socket client : held) try { client.close(); } catch (Exception ignored) {}
      held.clear();
    }
  }
}
