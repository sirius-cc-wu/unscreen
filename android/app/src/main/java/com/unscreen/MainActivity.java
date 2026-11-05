package com.unscreen;

import android.app.NativeActivity;
import android.os.Bundle;

public class MainActivity extends NativeActivity {
    public static volatile boolean IS_FOREGROUNDED = false;

    @Override
    protected void onResume() {
        super.onResume();
        IS_FOREGROUNDED = true;
    }

    @Override
    protected void onPause() {
        super.onPause();
        IS_FOREGROUNDED = false;
    }
}
