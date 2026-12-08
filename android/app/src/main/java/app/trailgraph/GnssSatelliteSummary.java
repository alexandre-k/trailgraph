package app.trailgraph;

import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Satellite counts for one {@code GnssStatus} report, kept free of Android types so it runs in
 * plain JVM unit tests. {@link GnssStatusPlugin} copies the per-satellite arrays out of
 * {@code GnssStatus} and turns the result into the `gnssStatus` event payload.
 */
final class GnssSatelliteSummary {

    /** Counts for one constellation; {@code meanCn0DbHz} is null when no satellite had a signal. */
    static final class Constellation {

        final String name;
        final int used;
        final int inView;
        final Double meanCn0DbHz;

        Constellation(String name, int used, int inView, Double meanCn0DbHz) {
            this.name = name;
            this.used = used;
            this.inView = inView;
            this.meanCn0DbHz = meanCn0DbHz;
        }
    }

    // Values of android.location.GnssStatus.CONSTELLATION_* (stable since API 24; IRNSS API 29).
    static final int CONSTELLATION_GPS = 1;
    static final int CONSTELLATION_SBAS = 2;
    static final int CONSTELLATION_GLONASS = 3;
    static final int CONSTELLATION_QZSS = 4;
    static final int CONSTELLATION_BEIDOU = 5;
    static final int CONSTELLATION_GALILEO = 6;
    static final int CONSTELLATION_IRNSS = 7;

    final int satellitesUsed;
    final int satellitesInView;
    final Double meanCn0DbHz;
    final List<Constellation> constellations;

    private GnssSatelliteSummary(int satellitesUsed, int satellitesInView, Double meanCn0DbHz, List<Constellation> constellations) {
        this.satellitesUsed = satellitesUsed;
        this.satellitesInView = satellitesInView;
        this.meanCn0DbHz = meanCn0DbHz;
        this.constellations = Collections.unmodifiableList(constellations);
    }

    /**
     * Summarize parallel per-satellite arrays (same length): constellation type, whether the
     * satellite was used in the last fix, and its carrier-to-noise density in dB-Hz (0 = no signal).
     * Constellations are listed most-used first.
     */
    static GnssSatelliteSummary summarize(int[] constellationTypes, boolean[] usedInFix, float[] cn0DbHz) {
        int satelliteCount = constellationTypes.length;
        if (usedInFix.length != satelliteCount || cn0DbHz.length != satelliteCount) {
            throw new IllegalArgumentException("per-satellite arrays differ in length");
        }
        Map<String, long[]> countsByName = new LinkedHashMap<>(); // [used, inView, cn0Count]
        Map<String, Double> cn0SumByName = new LinkedHashMap<>();
        int satellitesUsed = 0;
        double cn0Sum = 0;
        int cn0Count = 0;

        for (int satelliteIndex = 0; satelliteIndex < satelliteCount; satelliteIndex++) {
            String name = constellationName(constellationTypes[satelliteIndex]);
            long[] counts = countsByName.get(name);
            if (counts == null) {
                counts = new long[3];
                countsByName.put(name, counts);
                cn0SumByName.put(name, 0.0);
            }
            counts[1] += 1;
            if (usedInFix[satelliteIndex]) {
                counts[0] += 1;
                satellitesUsed += 1;
            }
            float signal = cn0DbHz[satelliteIndex];
            if (signal > 0 && !Float.isNaN(signal)) {
                counts[2] += 1;
                cn0SumByName.put(name, cn0SumByName.get(name) + signal);
                cn0Sum += signal;
                cn0Count += 1;
            }
        }

        List<Constellation> constellations = new ArrayList<>();
        for (Map.Entry<String, long[]> entry : countsByName.entrySet()) {
            long[] counts = entry.getValue();
            Double meanCn0 = counts[2] > 0 ? roundToTenth(cn0SumByName.get(entry.getKey()) / counts[2]) : null;
            constellations.add(new Constellation(entry.getKey(), (int) counts[0], (int) counts[1], meanCn0));
        }
        Collections.sort(constellations, (left, right) -> left.used != right.used ? right.used - left.used : right.inView - left.inView);

        Double meanCn0 = cn0Count > 0 ? roundToTenth(cn0Sum / cn0Count) : null;
        return new GnssSatelliteSummary(satellitesUsed, satelliteCount, meanCn0, constellations);
    }

    static String constellationName(int constellationType) {
        switch (constellationType) {
            case CONSTELLATION_GPS:
                return "GPS";
            case CONSTELLATION_SBAS:
                return "SBAS";
            case CONSTELLATION_GLONASS:
                return "GLONASS";
            case CONSTELLATION_QZSS:
                return "QZSS";
            case CONSTELLATION_BEIDOU:
                return "BEIDOU";
            case CONSTELLATION_GALILEO:
                return "GALILEO";
            case CONSTELLATION_IRNSS:
                return "IRNSS";
            default:
                return "GNSS";
        }
    }

    private static double roundToTenth(double value) {
        return Math.round(value * 10.0) / 10.0;
    }
}
