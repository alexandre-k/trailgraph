package app.trailgraph;

import android.os.Bundle;
import com.getcapacitor.BridgeActivity;

public class MainActivity extends BridgeActivity {

    @Override
    public void onCreate(Bundle savedInstanceState) {
        // App-local plugins must be registered before the bridge starts in super.onCreate.
        registerPlugin(GnssStatusPlugin.class);
        super.onCreate(savedInstanceState);
    }
}
