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

/**
 * Live GNSS satellite status for the GPS telemetry pill (`web/js/gps-telemetry.js`).
 *
 * JS contract (plugin id `GnssStatus`):
 * - `startUpdates()` never shows a permission dialog. The WebView's geolocation prompt
 *   (Capacitor's `onGeolocationPermissionsShowPrompt`, triggered by `watchPosition`) is the app's
 *   only location request; a second concurrent request would be rejected by Android ("Can request
 *   only one set of permissions at a time"). With ACCESS_FINE_LOCATION already granted it
 *   registers a {@link GnssStatus.Callback} and resolves `{ registered: true }`; otherwise it
 *   remembers the request and resolves `{ registered: false, waitingForPermission: true }`. The
 *   callback is then registered as soon as the grant is seen: in `handleOnResume` (the permission
 *   dialog pauses and resumes the activity) or on the next `startUpdates()` call, which JS makes
 *   after its first location fix. Rejects `UNAVAILABLE` when the device has no GNSS.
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
        updatesRequested = true;
        JSObject result = new JSObject();
        if (!hasPreciseLocationPermission()) {
            // Do not request here: the WebView geolocation prompt owns the one permission dialog.
            result.put("registered", false);
            result.put("waitingForPermission", true);
            call.resolve(result);
            return;
        }
        try {
            registerCallback();
        } catch (SecurityException securityException) {
            result.put("registered", false);
            result.put("waitingForPermission", true);
            call.resolve(result);
            return;
        }
        if (!isRegistered) {
            updatesRequested = false;
            call.unavailable("GNSS status updates are not supported on this device");
            return;
        }
        result.put("registered", true);
        result.put("waitingForPermission", false);
        call.resolve(result);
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
        // Also the path that picks up a grant made in the WebView's geolocation dialog (or later in
        // Settings): the dialog pauses the activity, so the grant is visible here on resume.
        if (updatesRequested && hasPreciseLocationPermission()) {
            try {
                registerCallback();
            } catch (SecurityException securityException) {
                // Revoked between the check and the call; stay pending until the next grant.
            }
        }
    }

    @Override
    protected void handleOnDestroy() {
        updatesRequested = false;
        unregisterCallback();
        super.handleOnDestroy();
    }

    private boolean hasPreciseLocationPermission() {
        return (
            getPermissionState(LOCATION_ALIAS) == PermissionState.GRANTED &&
            ContextCompat.checkSelfPermission(getContext(), Manifest.permission.ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED
        );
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
