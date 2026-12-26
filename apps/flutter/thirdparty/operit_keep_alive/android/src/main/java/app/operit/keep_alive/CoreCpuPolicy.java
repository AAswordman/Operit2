package app.operit.keep_alive;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** Main-thread state shared across service attachments. Only a confirmed idle snapshot permits sleep. */
final class CoreCpuPolicy {
    private boolean interactive = true;
    private boolean idle;
    private long revision = -1;
    private int deliveries;

    void setInteractive(boolean value) { interactive = value; }

    /** Rejects out-of-order snapshots. Missing end times include running and waiting work. */
    boolean accept(JSONObject snapshot) throws JSONException {
        if (snapshot.getInt("schemaVersion") != 1) throw new JSONException("Unsupported work schema");
        long next = nonNegativeLong(snapshot.get("revision"));
        if (next <= revision) return false;
        JSONArray works = snapshot.getJSONArray("works");
        boolean finished = true;
        for (int i = 0; i < works.length(); i++) {
            JSONObject work = works.getJSONObject(i);
            if (work.isNull("endedAtMillis")) finished = false;
            else nonNegativeLong(work.get("endedAtMillis"));
        }
        revision = next;
        idle = finished;
        return true;
    }

    private static long nonNegativeLong(Object value) throws JSONException {
        if ((value instanceof Long || value instanceof Integer) && ((Number) value).longValue() >= 0) {
            return ((Number) value).longValue();
        }
        throw new JSONException("Expected a non-negative integer in work snapshot");
    }

    void invalidate() { idle = false; }
    void beginDelivery() { deliveries++; }
    void endDelivery() {
        if (deliveries == 0) throw new IllegalStateException("Unbalanced schedule delivery");
        deliveries--;
    }
    boolean shouldHoldCpu() { return interactive || !idle || deliveries > 0; }
}
