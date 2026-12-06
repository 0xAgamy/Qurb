package org.qurb.spike.blepeer

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.ui.Modifier
import androidx.core.content.FileProvider

/** Single-activity spike host. No service, no navigation, no persistence beyond the capture file. */
class MainActivity : ComponentActivity() {

    private val controller: BlePeerController by lazy { BlePeerController(applicationContext) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            MaterialTheme {
                Surface(Modifier.fillMaxSize()) {
                    QurbSpikeApp(controller) { shareCapture() }
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        controller.refreshPermissions()
    }

    override fun onDestroy() {
        // Rotation recreates the activity; only a real finish should close the capture.
        if (isFinishing) controller.close()
        super.onDestroy()
    }

    private fun shareCapture() {
        val file = controller.captureFile() ?: return
        val uri = FileProvider.getUriForFile(this, "$packageName.fileprovider", file)
        val intent = Intent(Intent.ACTION_SEND).apply {
            type = "application/x-ndjson"
            putExtra(Intent.EXTRA_STREAM, uri)
            putExtra(Intent.EXTRA_SUBJECT, file.name)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        startActivity(Intent.createChooser(intent, "Share capture"))
    }
}
