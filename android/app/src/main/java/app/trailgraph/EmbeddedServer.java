package app.trailgraph;

import android.content.Context;
import android.util.Log;
import java.io.BufferedReader;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.Map;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * The TrailGraph server (the same Rust binary as the backend, src/main.rs) running inside the
 * app, so History, automatic names, RelateDB Cypher queries, Refresh VLM, Create POI and
 * Export / Import work on Android without any external server.
 *
 * scripts/build-apk.mjs cross-compiles it for Android and packages it as
 * lib/&lt;abi&gt;/libtrailgraph_server.so (native libraries are the only files an app may execute),
 * plus assets/trailgraph_embedded_server.json with the port and the build's llama-server URL.
 * It listens on 127.0.0.1 only and keeps its RelateDB (trailgraph.rl) and map images in the app's
 * private files directory, which survives app updates and is removed on uninstall.
 */
final class EmbeddedServer {

    private static final String TAG = "TrailGraphServer";
    private static final String EXECUTABLE_NAME = "libtrailgraph_server.so";
    private static final String CONFIG_ASSET = "trailgraph_embedded_server.json";
    private static final String DATA_DIRECTORY_NAME = "trailgraph";

    private static Process serverProcess;

    private EmbeddedServer() {}

    /** Start the server unless it already runs; failures are logged (the web app reports them). */
    static synchronized void start(Context context) {
        if (serverProcess != null && serverProcess.isAlive()) return;
        JSONObject config = readConfig(context);
        if (config == null || !config.optBoolean("enabled", false)) {
            Log.i(TAG, "embedded server disabled in this build (external TRAILGRAPH_BACKEND_URL)");
            return;
        }
        File executable = new File(context.getApplicationInfo().nativeLibraryDir, EXECUTABLE_NAME);
        if (!executable.canExecute()) {
            Log.e(TAG, "missing or not executable: " + executable);
            return;
        }
        File dataDirectory = new File(context.getFilesDir(), DATA_DIRECTORY_NAME);
        if (!dataDirectory.isDirectory() && !dataDirectory.mkdirs()) {
            Log.e(TAG, "cannot create " + dataDirectory);
            return;
        }
        ProcessBuilder processBuilder = new ProcessBuilder(executable.getAbsolutePath());
        processBuilder.directory(dataDirectory);
        processBuilder.redirectErrorStream(true);
        Map<String, String> environment = processBuilder.environment();
        environment.put("PORT", String.valueOf(config.optInt("port")));
        environment.put("BIND_ADDRESS", "127.0.0.1");
        environment.put("DATA_DIR", dataDirectory.getAbsolutePath());
        // No static files: the WebView loads the UI from the APK's assets.
        environment.put("STATIC_DIR", new File(dataDirectory, "static").getAbsolutePath());
        String vlmUrl = config.optString("vlmUrl", "");
        if (!vlmUrl.isEmpty()) environment.put("VLM_URL", vlmUrl);
        String vlmModel = config.optString("vlmModel", "");
        if (!vlmModel.isEmpty()) environment.put("VLM_MODEL", vlmModel);
        try {
            serverProcess = processBuilder.start();
        } catch (IOException startError) {
            Log.e(TAG, "cannot start " + executable, startError);
            return;
        }
        Log.i(TAG, "started on 127.0.0.1:" + config.optInt("port") + ", data in " + dataDirectory);
        forwardOutputToLog(serverProcess);
    }

    /** Stop the server (the app is finishing). */
    static synchronized void stop() {
        if (serverProcess == null) return;
        serverProcess.destroy();
        serverProcess = null;
        Log.i(TAG, "stopped");
    }

    private static JSONObject readConfig(Context context) {
        try (InputStream configStream = context.getAssets().open(CONFIG_ASSET)) {
            byte[] configBytes = new byte[configStream.available()];
            int readCount = configStream.read(configBytes);
            return new JSONObject(new String(configBytes, 0, Math.max(readCount, 0), StandardCharsets.UTF_8));
        } catch (IOException | JSONException configError) {
            Log.e(TAG, "cannot read assets/" + CONFIG_ASSET, configError);
            return null;
        }
    }

    private static void forwardOutputToLog(Process process) {
        Thread outputThread = new Thread(() -> {
            try (BufferedReader outputReader = new BufferedReader(
                    new InputStreamReader(process.getInputStream(), StandardCharsets.UTF_8))) {
                String outputLine;
                while ((outputLine = outputReader.readLine()) != null) Log.i(TAG, outputLine);
            } catch (IOException readError) {
                Log.w(TAG, "server output closed", readError);
            }
            try {
                Log.i(TAG, "server exited with code " + process.waitFor());
            } catch (InterruptedException interrupted) {
                Thread.currentThread().interrupt();
            }
        }, "trailgraph-server-log");
        outputThread.setDaemon(true);
        outputThread.start();
    }
}
