package app.trailgraph;

import android.os.Bundle;
import com.getcapacitor.BridgeActivity;

public class MainActivity extends BridgeActivity {

    @Override
    public void onCreate(Bundle savedInstanceState) {
        // Start the embedded TrailGraph server first: the web app's first requests wait for it.
        EmbeddedServer.start(getApplicationContext());
        // App-local plugins must be registered before the bridge starts in super.onCreate.
        registerPlugin(GnssStatusPlugin.class);
        super.onCreate(savedInstanceState);
    }

    @Override
    public void onResume() {
        super.onResume();
        // Android may have killed the server while the app was in the background.
        EmbeddedServer.start(getApplicationContext());
    }

    @Override
    public void onDestroy() {
        if (isFinishing()) EmbeddedServer.stop();
        super.onDestroy();
    }
}
