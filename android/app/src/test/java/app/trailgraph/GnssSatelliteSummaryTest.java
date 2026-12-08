package app.trailgraph;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

import org.junit.Test;

public class GnssSatelliteSummaryTest {

    @Test
    public void countsUsedAndInViewPerConstellation() {
        GnssSatelliteSummary summary = GnssSatelliteSummary.summarize(
            new int[] {
                GnssSatelliteSummary.CONSTELLATION_GPS,
                GnssSatelliteSummary.CONSTELLATION_GPS,
                GnssSatelliteSummary.CONSTELLATION_GPS,
                GnssSatelliteSummary.CONSTELLATION_GALILEO,
                GnssSatelliteSummary.CONSTELLATION_QZSS,
            },
            new boolean[] { true, true, false, true, false },
            new float[] { 40f, 36f, 0f, 30f, 21f }
        );

        assertEquals(3, summary.satellitesUsed);
        assertEquals(5, summary.satellitesInView);
        assertEquals(31.8, summary.meanCn0DbHz, 1e-9); // (40 + 36 + 30 + 21) / 4, no-signal satellite skipped
        assertEquals(3, summary.constellations.size());

        GnssSatelliteSummary.Constellation gps = summary.constellations.get(0);
        assertEquals("GPS", gps.name);
        assertEquals(2, gps.used);
        assertEquals(3, gps.inView);
        assertEquals(38.0, gps.meanCn0DbHz, 1e-9);
        assertEquals("GALILEO", summary.constellations.get(1).name);
        assertEquals("QZSS", summary.constellations.get(2).name);
        assertEquals(0, summary.constellations.get(2).used);
    }

    @Test
    public void reportsZeroSatellitesWithoutInventingSignal() {
        GnssSatelliteSummary summary = GnssSatelliteSummary.summarize(new int[0], new boolean[0], new float[0]);
        assertEquals(0, summary.satellitesUsed);
        assertEquals(0, summary.satellitesInView);
        assertNull(summary.meanCn0DbHz);
        assertEquals(0, summary.constellations.size());
    }

    @Test
    public void namesEveryConstellationType() {
        assertEquals("BEIDOU", GnssSatelliteSummary.constellationName(GnssSatelliteSummary.CONSTELLATION_BEIDOU));
        assertEquals("GLONASS", GnssSatelliteSummary.constellationName(GnssSatelliteSummary.CONSTELLATION_GLONASS));
        assertEquals("SBAS", GnssSatelliteSummary.constellationName(GnssSatelliteSummary.CONSTELLATION_SBAS));
        assertEquals("IRNSS", GnssSatelliteSummary.constellationName(GnssSatelliteSummary.CONSTELLATION_IRNSS));
        assertEquals("GNSS", GnssSatelliteSummary.constellationName(0));
    }

    @Test(expected = IllegalArgumentException.class)
    public void rejectsMismatchedArrays() {
        GnssSatelliteSummary.summarize(new int[] { 1 }, new boolean[0], new float[] { 30f });
    }
}
