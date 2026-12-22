package dev.livtvee.tv.app

import android.Manifest
import android.app.AlarmManager
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import dev.livtvee.tv.R
import dev.livtvee.tv.core.Reminder

/** Extra that tells [MainActivity] which channel to open (from a reminder notification). */
const val EXTRA_CHANNEL = "dev.livtvee.tv.CHANNEL"

/** True while the app is on screen; then the in-app reminder shows instead of a notification. */
object AppVisibility {
    @Volatile
    var foreground = false
}

/**
 * Schedules a system alarm a minute before each reminder, so it still fires when the app is
 * closed. The alarm is inexact by up to a few minutes on idle devices, which suits a TV guide.
 */
class ReminderScheduler(private val context: Context) {
    private val alarms = context.getSystemService(AlarmManager::class.java)

    private fun pending(r: Reminder, flags: Int): PendingIntent? {
        val intent = Intent(context, ReminderReceiver::class.java)
            .putExtra("channelId", r.channelId)
            .putExtra("channelName", r.channelName)
            .putExtra("title", r.title)
            .putExtra("startMs", r.startMs)
        return PendingIntent.getBroadcast(context, requestCode(r), intent, flags or PendingIntent.FLAG_IMMUTABLE)
    }

    fun schedule(r: Reminder) {
        val pi = pending(r, PendingIntent.FLAG_UPDATE_CURRENT) ?: return
        alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, r.startMs - 60_000, pi)
    }

    fun cancel(r: Reminder) {
        pending(r, PendingIntent.FLAG_NO_CREATE)?.let(alarms::cancel)
    }

    companion object {
        fun requestCode(r: Reminder) = (r.channelId + r.startMs).hashCode()
    }
}

class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (AppVisibility.foreground) return // the in-app reminder handles it
        if (Build.VERSION.SDK_INT >= 33 &&
            context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        val nm = context.getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            nm.createNotificationChannel(
                NotificationChannel("reminders", "Programme reminders", NotificationManager.IMPORTANCE_HIGH),
            )
        }
        val channelId = intent.getStringExtra("channelId") ?: return
        val open = Intent(context, MainActivity::class.java)
            .putExtra(EXTRA_CHANNEL, channelId)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)
        val tap = PendingIntent.getActivity(
            context,
            channelId.hashCode(),
            open,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val title = intent.getStringExtra("title").orEmpty()
        val name = intent.getStringExtra("channelName").orEmpty()
        val n = NotificationCompat.Builder(context, "reminders")
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText("Starts in a minute on $name. Select to watch.")
            .setContentIntent(tap)
            .setAutoCancel(true)
            .setCategory(NotificationCompat.CATEGORY_REMINDER)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .build()
        nm.notify(channelId.hashCode(), n)
    }
}
