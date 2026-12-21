package com.zying.anima

import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import java.io.File

class MainActivity : FlutterActivity() {
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "anima/local_storage")
            .setMethodCallHandler { call, result ->
                when (call.method) {
                    "databasePath" -> result.success(File(noBackupFilesDir, "companion.sqlite3").absolutePath)
                    else -> result.notImplemented()
                }
            }
    }
}
