package app.operit.keep_alive;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;
import org.junit.Test;
import static org.junit.Assert.*;

public class CoreCpuPolicyTest {
    private final CoreCpuPolicy policy = new CoreCpuPolicy();

    private boolean publish(int revision, String works) throws JSONException {
        return policy.accept(new JSONObject().put("schemaVersion", 1).put("revision", revision)
            .put("works", new JSONArray(works)));
    }

    @Test public void screenOffWaitsForLastWorkAndReacquiresForWaiting() throws Exception {
        policy.setInteractive(false);
        assertTrue(policy.shouldHoldCpu());
        publish(0, "[]");
        assertFalse(policy.shouldHoldCpu());
        policy.setInteractive(true);
        assertTrue(policy.shouldHoldCpu());
        publish(1, "[{\"endedAtMillis\":null}]");
        policy.setInteractive(false);
        assertTrue(policy.shouldHoldCpu());
        publish(2, "[{\"endedAtMillis\":1700000000123}]");
        assertFalse(policy.shouldHoldCpu());
        publish(3, "[{\"endedAtMillis\":5},{\"status\":\"waiting\"}]");
        assertTrue(policy.shouldHoldCpu());
        assertFalse(publish(2, "[]"));
        assertFalse(publish(3, "[]"));
        assertTrue(policy.shouldHoldCpu());
    }

    @Test public void invalidSnapshotCannotAdvanceRevision() throws Exception {
        policy.setInteractive(false);
        publish(1, "[]");
        assertThrows(JSONException.class, () -> publish(2, "[{\"endedAtMillis\":false}]"));
        policy.invalidate();
        assertTrue(policy.shouldHoldCpu());
        assertTrue(publish(2, "[]"));
        assertFalse(policy.shouldHoldCpu());
    }

    @Test public void overlappingAlarmsAndWorkAreIndependent() throws Exception {
        policy.setInteractive(false);
        publish(1, "[]");
        policy.beginDelivery();
        policy.beginDelivery();
        policy.endDelivery();
        assertTrue(policy.shouldHoldCpu());
        publish(2, "[{}]");
        policy.endDelivery();
        assertTrue(policy.shouldHoldCpu());
        publish(3, "[]");
        assertFalse(policy.shouldHoldCpu());
        assertThrows(IllegalStateException.class, policy::endDelivery);
    }
}
