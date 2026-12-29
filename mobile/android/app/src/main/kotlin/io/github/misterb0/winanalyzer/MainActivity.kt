package io.github.misterb0.winanalyzer

import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    private var device: Device? = null

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        device = Device(this).also {
            MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "winanalyzer/device")
                .setMethodCallHandler(it)
        }
    }

    override fun onDestroy() {
        device?.close()
        super.onDestroy()
    }
}
