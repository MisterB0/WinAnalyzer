package io.github.misterb0.winanalyzer

import android.app.Activity
import android.app.AppOpsManager
import android.app.usage.StorageStatsManager
import android.content.ActivityNotFoundException
import android.content.Intent
import android.graphics.Bitmap
import android.media.MediaScannerConnection
import android.media.ThumbnailUtils
import android.net.Uri
import android.os.Environment
import android.os.Process
import android.os.storage.StorageManager
import android.provider.Settings
import android.util.Size
import androidx.core.graphics.drawable.toBitmap
import io.flutter.plugin.common.MethodCall
import io.flutter.plugin.common.MethodChannel
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.concurrent.Executors

/** What only Android can do. The other side is lib/device.dart. */
class Device(private val activity: Activity) : MethodChannel.MethodCallHandler {
    private val workers = Executors.newFixedThreadPool(4)

    fun close() = workers.shutdown()

    override fun onMethodCall(call: MethodCall, result: MethodChannel.Result) {
        when (call.method) {
            "access" -> result.success(access())
            "requestAccess" -> {
                openPage(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION)
                result.success(access())
            }
            "storage" -> result.success(Environment.getExternalStorageDirectory().path)
            "preview" -> later(result) {
                preview(
                    File(call.argument<String>("path")!!),
                    call.argument<Boolean>("video")!!,
                    call.argument<Int>("pixels")!!,
                )
            }
            "forget" -> {
                val paths = call.arguments<List<String>>()!!
                MediaScannerConnection.scanFile(activity, paths.toTypedArray(), null, null)
                result.success(null)
            }
            "canReadApps" -> result.success(canReadApps())
            "requestApps" -> {
                openPage(Settings.ACTION_USAGE_ACCESS_SETTINGS)
                result.success(null)
            }
            "apps" -> later(result) { apps() }
            "openApp" -> {
                val app = Uri.fromParts("package", call.arguments<String>()!!, null)
                activity.startActivity(
                    Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, app)
                )
                result.success(null)
            }
            else -> result.notImplemented()
        }
    }

    /** Does slow work without holding up the picture. */
    private fun later(result: MethodChannel.Result, work: () -> Any?) {
        workers.execute {
            val answer = runCatching(work)
            activity.runOnUiThread {
                answer.fold(result::success) { result.error("failed", it.message, null) }
            }
        }
    }

    private fun access() = if (Environment.isExternalStorageManager()) "granted" else "unknown"

    private fun openPage(action: String) {
        val app = Uri.fromParts("package", activity.packageName, null)
        try {
            activity.startActivity(Intent(action, app))
        } catch (_: ActivityNotFoundException) {
            // Some devices only have the page for all apps.
            val general = if (action == Settings.ACTION_USAGE_ACCESS_SETTINGS) action
            else Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION
            activity.startActivity(Intent(general))
        }
    }

    private fun preview(file: File, isVideo: Boolean, pixels: Int): ByteArray {
        val size = Size(pixels, pixels)
        val image = if (isVideo) ThumbnailUtils.createVideoThumbnail(file, size, null)
        else ThumbnailUtils.createImageThumbnail(file, size, null)
        return image.encode(Bitmap.CompressFormat.JPEG)
    }

    private fun Bitmap.encode(format: Bitmap.CompressFormat): ByteArray =
        ByteArrayOutputStream().also { compress(format, 85, it) }.toByteArray()

    private fun canReadApps(): Boolean {
        val mode = activity.getSystemService(AppOpsManager::class.java).unsafeCheckOpNoThrow(
            AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), activity.packageName,
        )
        return mode == AppOpsManager.MODE_ALLOWED
    }

    /** All apps that can be started, each with its data and cache. */
    private fun apps(): List<Map<String, Any?>> {
        val packages = activity.packageManager
        val stats = activity.getSystemService(StorageStatsManager::class.java)
        val starters = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
        return packages.queryIntentActivities(starters, 0)
            .map { it.activityInfo.applicationInfo }
            .distinctBy { it.packageName }
            .mapNotNull { app ->
                runCatching {
                    val size = stats.queryStatsForPackage(
                        StorageManager.UUID_DEFAULT, app.packageName, Process.myUserHandle(),
                    )
                    mapOf(
                        "id" to app.packageName,
                        "name" to app.loadLabel(packages).toString(),
                        // The cache is part of the data.
                        "bytes" to size.appBytes + size.dataBytes,
                        "icon" to app.loadIcon(packages).toBitmap(96, 96)
                            .encode(Bitmap.CompressFormat.PNG),
                    )
                }.getOrNull()
            }
    }
}
