package app.hush

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BleFramesTest {
    @Test fun frameSizeFollowsTheMtuAndTheLimit() {
        assertEquals(20, BleFrames.frameSize(23, 244))
        assertEquals(185, BleFrames.frameSize(188, 244))
        assertEquals(244, BleFrames.frameSize(517, 244))
        assertEquals(1, BleFrames.frameSize(0, 244))
    }

    @Test fun presenceIsTheTokenThenTheLargestFrameBigEndian() {
        val token = ByteArray(8) { it.toByte() }
        assertArrayEquals(token + byteArrayOf(0, 244.toByte()), BleFrames.presence(token, 517, 244))
        assertArrayEquals(token + byteArrayOf(0, 20), BleFrames.presence(token, 23, 244))
        // A limit above 255 shows in the high byte.
        assertArrayEquals(token + byteArrayOf(1, 0x2c), BleFrames.presence(token, 1000, 300))
    }

    @Test fun notificationsOnlyWhenTheFirstBitIsSet() {
        assertTrue(BleFrames.notificationsOn(byteArrayOf(1, 0)))
        assertTrue(BleFrames.notificationsOn(byteArrayOf(3, 0)))
        assertFalse(BleFrames.notificationsOn(byteArrayOf(0, 0)))
        assertFalse(BleFrames.notificationsOn(byteArrayOf(1)))
        assertFalse(BleFrames.notificationsOn(null))
    }

    @Test fun outboxKeepsOrderAndForgetsAGoneLink() {
        val o = Outbox()
        o.add(1u, byteArrayOf(1)); o.add(2u, byteArrayOf(2)); o.add(1u, byteArrayOf(3)); o.add(2u, byteArrayOf(4))
        o.drop(1u)
        assertEquals(2, o.size)
        assertEquals(2u, o.peek()!!.first); assertArrayEquals(byteArrayOf(2), o.peek()!!.second)
        o.pop()
        assertArrayEquals(byteArrayOf(4), o.peek()!!.second)
        o.pop()
        assertNull(o.peek())
    }

    @Test fun outboxIsBounded() {
        val o = Outbox(max = 3)
        repeat(10) { o.add(1u, byteArrayOf(it.toByte())) }
        assertEquals(3, o.size)
        assertArrayEquals(byteArrayOf(0), o.peek()!!.second)
    }
}
