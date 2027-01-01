package dev.livtvee.tv.app

import dev.livtvee.tv.providers.jiotv.SUBSCRIPTION_REQUIRED_MSG
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NotInPlanTest {
    @Test
    fun onlyPlanRefusalsEveryWayCount() {
        // What the logs show for Nick, Sony and Colors: refused for the plan by every way.
        assertTrue(isNotInPlan(listOf("$SUBSCRIPTION_REQUIRED_MSG (JioTV error 3012)", SUBSCRIPTION_REQUIRED_MSG, SUBSCRIPTION_REQUIRED_MSG)))
        // A network or stream error on any way means the plan may still have it.
        assertFalse(isNotInPlan(listOf(SUBSCRIPTION_REQUIRED_MSG, "The channel's server refused the stream (error 404).")))
        assertFalse(isNotInPlan(emptyList()))
    }
}
