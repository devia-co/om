package co.devia.om

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/**
 * Keeps a voice note going while om is off the screen. Android only lets an
 * app hear the microphone out of sight while it runs a service like this
 * one, which shows that it is listening for as long as it is.
 *
 * It does no recording itself: it is there from the moment a voice note
 * starts until it ends, however it ends.
 */
class RecordingService : Service() {
    private val watching = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    override fun onCreate() {
        super.onCreate()
        val om = (application as OmApplication).om
        // Said at once: Android stops an app whose service was started to be
        // shown and then does not show itself.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            startForeground(NOTIFICATION, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE)
        } else {
            startForeground(NOTIFICATION, notification())
        }
        watching.launch {
            om.listening.first { !it }
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // "Stop" on the notification ends the voice note as the button on
        // the screen does: it is added to the log.
        if (intent?.action == STOP) (application as OmApplication).om.stopRecording()
        // If Android ends the app, there is no recording to come back to.
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        watching.cancel()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun notification(): Notification {
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            // Quiet: it says something is happening, it does not ask for attention.
            NotificationChannel(CHANNEL, getString(R.string.recording_channel), NotificationManager.IMPORTANCE_LOW),
        )
        val open =
            PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val stop =
            PendingIntent.getService(
                this,
                0,
                Intent(this, RecordingService::class.java).setAction(STOP),
                PendingIntent.FLAG_IMMUTABLE,
            )
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_recording)
            .setContentTitle(getString(R.string.recording_notification))
            .setContentIntent(open)
            .setOngoing(true)
            .addAction(Notification.Action.Builder(null, getString(R.string.stop), stop).build())
            .build()
    }

    companion object {
        /** The notification that says om is listening. */
        const val NOTIFICATION = 1
        private const val CHANNEL = "recording"
        private const val STOP = "co.devia.om.STOP_RECORDING"

        /** Called when a voice note starts, with om on the screen. */
        fun start(context: Context) {
            context.startForegroundService(Intent(context, RecordingService::class.java))
        }
    }
}
