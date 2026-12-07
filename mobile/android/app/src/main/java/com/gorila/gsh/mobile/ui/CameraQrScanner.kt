package com.gorila.gsh.mobile.ui

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.google.mlkit.vision.barcode.BarcodeScanning
import com.google.mlkit.vision.barcode.BarcodeScanner
import com.google.mlkit.vision.common.InputImage
import com.gorila.gsh.mobile.R
import java.util.concurrent.Executors
import java.util.concurrent.ExecutorService

@Composable
fun CameraQrScanner(onCode: (String) -> Unit) {
    val context = LocalContext.current
    var allowed by remember { mutableStateOf(ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) }
    val requestPermission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed = it }
    if (allowed) {
        val lifecycleOwner = LocalLifecycleOwner.current
        var boundProvider: ProcessCameraProvider? = null
        var analyzerExecutor: ExecutorService? = null
        var barcodeScanner: BarcodeScanner? = null
        AndroidView(
            modifier = Modifier.fillMaxWidth().height(190.dp),
            factory = { viewContext ->
                val previewView = PreviewView(viewContext)
                val cameraProvider = ProcessCameraProvider.getInstance(viewContext)
                val executor = Executors.newSingleThreadExecutor()
                analyzerExecutor = executor
                cameraProvider.addListener({
                    val provider = cameraProvider.get()
                    boundProvider = provider
                    val preview = Preview.Builder().build().also { it.surfaceProvider = previewView.surfaceProvider }
                    val scanner = BarcodeScanning.getClient()
                    barcodeScanner = scanner
                    val analysis = ImageAnalysis.Builder().setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST).build()
                    analysis.setAnalyzer(executor) { imageProxy ->
                        val mediaImage = imageProxy.image
                        if (mediaImage == null) imageProxy.close() else {
                            scanner.process(InputImage.fromMediaImage(mediaImage, imageProxy.imageInfo.rotationDegrees))
                                .addOnSuccessListener { codes -> codes.firstOrNull()?.rawValue?.let(onCode) }
                                .addOnCompleteListener { imageProxy.close() }
                        }
                    }
                    runCatching { provider.unbindAll(); provider.bindToLifecycle(lifecycleOwner, CameraSelector.DEFAULT_BACK_CAMERA, preview, analysis) }
                }, ContextCompat.getMainExecutor(viewContext))
                previewView
            },
            onRelease = {
                boundProvider?.unbindAll()
                analyzerExecutor?.shutdown()
                barcodeScanner?.close()
            },
        )
    } else {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text(stringResource(R.string.camera_permission))
            Button(onClick = { requestPermission.launch(Manifest.permission.CAMERA) }, modifier = Modifier.heightIn(min = 48.dp)) { Text(stringResource(R.string.camera_allow)) }
        }
    }
}
