package app.trailgraph;

import android.Manifest;
import android.content.Context;
import android.content.pm.PackageManager;
import android.location.GnssStatus;
import android.location.LocationManager;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import androidx.annotation.NonNull;
import androidx.annotation.RequiresApi;
import androidx.core.content.ContextCompat;
import com.getcapacitor.JSArray;
import com.getcapacitor.JSObject;
import com.getcapacitor.PermissionState;
import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;
import com.getcapacitor.annotation.Permission;
import com.getcapacitor.annotation.PermissionCallback;

/**
 * Live GNSS satellite status for the GPS telemetry pill (`web/js/gps-telemetry.js`).
 *
 * JS contract (plugin id `GnssStatus`):
 * - `startUpdates()` asks for ACCESS_FINE_LOCATION if needed, then registers a
 *   {@link GnssStatus.Callback}; rejects when permission is denied or the device has no GNSS.
 * - `stopUpdates()` unregisters the callback.
 * - `getStatus()` resolves the latest status, or `{}` before the first report.
 * - event `gnssStatus`: `{ satellitesUsed, satellitesInView, meanCn0, constellations:
 *   [{ name, used, inView, meanSnr }], timestampMs }`, about once per second while running.
 *
 * The callback is dropped while the activity is paused and restored on resume, so a phone in a
 * pocket with the screen off does not keep the GNSS status stream alive.
 */
@CapacitorPlugin(
    name = "GnssStatus",
    permissions = { @Permission(alias = GnssStatusPlugin.LOCATION_ALIAS, strings = { Manifest.permission.ACCESS_FINE_LOCATION }) }
)
public class GnssStatusPlugin extends Plugin {

    static final String LOCATION_ALIAS = "location";
    private static final String STATUS_EVENT = "gnssStatus";

    private LocationManager locationManager;
    private GnssStatus.Callback gnssStatusCallback;
    private boolean isRegistered = false;
    private boolean updatesRequested = false;
    private JSObject latestStatus = new JSObject();

    @Override
    public void load() {
        locationManager = (LocationManager) getContext().getSystemService(Context.LOCATION_SERVICE);
    }

    @PluginMethod
    public void startUpdates(PluginCall call) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.N) {
            call.unavailable("GNSS status needs Android 7.0 or newer");
            return;
        }
        if (locationManager == null) {
            call.unavailable("This device has no location service");
            return;
        }
        if (getPermissionState(LOCATION_ALIAS) != PermissionState.GRANTED) {
            requestPermissionForAlias(LOCATION_ALIAS, call, "locationPermissionCallback");
            return;
        }
        beginUpdates(call);
    }

    @PermissionCallback
    private void locationPermissionCallback(PluginCall call) {
        if (getPermissionState(LOCATION_ALIAS) == PermissionState.GRANTED) {
            beginUpdates(call);
        } else {
            call.reject("Precise location permission was denied", "PERMISSION_DENIED");
        }
    }

    @PluginMethod
    public void stopUpdates(PluginCall call) {
        updatesRequested = false;
        unregisterCallback();
        call.resolve();
    }

    @PluginMethod
    public void getStatus(PluginCall call) {
        call.resolve(latestStatus);
    }

    @Override
    protected void handleOnPause() {
        unregisterCallback();
        super.handleOnPause();
    }

    @Override
    protected void handleOnResume() {
        super.handleOnResume();
        if (updatesRequested && getPermissionState(LOCATION_ALIAS) == PermissionState.GRANTED) {
            try {
                registerCallback();
            } catch (SecurityException securityException) {
                // Permission was revoked in Settings while paused; JS keeps showing "N/A".
                updatesRequested = false;
            }
        }
    }

    @Override
    protected void handleOnDestroy() {
        updatesRequested = false;
        unregisterCallback();
        super.handleOnDestroy();
    }

    private void beginUpdates(PluginCall call) {
        updatesRequested = true;
        try {
            registerCallback();
            call.resolve();
        } catch (SecurityException securityException) {
            updatesRequested = false;
            call.reject("Location permission is missing", "PERMISSION_DENIED", securityException);
        }
    }

    private void registerCallback() {
        if (isRegistered || Build.VERSION.SDK_INT < Build.VERSION_CODES.N) return;
        if (ContextCompat.checkSelfPermission(getContext(), Manifest.permission.ACCESS_FINE_LOCATION) != PackageManager.PERMISSION_GRANTED) {
            throw new SecurityException("ACCESS_FINE_LOCATION is not granted");
        }
        if (gnssStatusCallback == null) gnssStatusCallback = createCallback();
        boolean registered;
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            registered = locationManager.registerGnssStatusCallback(ContextCompat.getMainExecutor(getContext()), gnssStatusCallback);
        } else {
            registered = locationManager.registerGnssStatusCallback(gnssStatusCallback, new Handler(Looper.getMainLooper()));
        }
        isRegistered = registered;
    }

    private void unregisterCallback() {
        if (!isRegistered || gnssStatusCallback == null || Build.VERSION.SDK_INT < Build.VERSION_CODES.N) return;
        locationManager.unregisterGnssStatusCallback(gnssStatusCallback);
        isRegistered = false;
    }

    @RequiresApi(api = Build.VERSION_CODES.N)
    private GnssStatus.Callback createCallback() {
        return new GnssStatus.Callback() {
            @Override
            public void onSatelliteStatusChanged(@NonNull GnssStatus status) {
                latestStatus = summarizeStatus(status);
                notifyListeners(STATUS_EVENT, latestStatus);
            }
        };
    }

    /** The `gnssStatus` event payload for one report (counting lives in GnssSatelliteSummary). */
    @RequiresApi(api = Build.VERSION_CODES.N)
    static JSObject summarizeStatus(GnssStatus status) {
        int satelliteCount = status.getSatelliteCount();
        int[] constellationTypes = new int[satelliteCount];
        boolean[] usedInFix = new boolean[satelliteCount];
        float[] cn0DbHz = new float[satelliteCount];
        for (int satelliteIndex = 0; satelliteIndex < satelliteCount; satelliteIndex++) {
            constellationTypes[satelliteIndex] = status.getConstellationType(satelliteIndex);
            usedInFix[satelliteIndex] = status.usedInFix(satelliteIndex);
            cn0DbHz[satelliteIndex] = status.getCn0DbHz(satelliteIndex);
        }
        GnssSatelliteSummary summary = GnssSatelliteSummary.summarize(constellationTypes, usedInFix, cn0DbHz);

        JSArray constellations = new JSArray();
        for (GnssSatelliteSummary.Constellation group : summary.constellations) {
            JSObject constellation = new JSObject();
            constellation.put("name", group.name);
            constellation.put("used", group.used);
            constellation.put("inView", group.inView);
            if (group.meanCn0DbHz != null) constellation.put("meanSnr", group.meanCn0DbHz.doubleValue());
            constellations.put(constellation);
        }
        JSObject payload = new JSObject();
        payload.put("satellitesUsed", summary.satellitesUsed);
        payload.put("satellitesInView", summary.satellitesInView);
        if (summary.meanCn0DbHz != null) payload.put("meanCn0", summary.meanCn0DbHz.doubleValue());
        payload.put("constellations", constellations);
        payload.put("timestampMs", System.currentTimeMillis());
        return payload;
    }
}
