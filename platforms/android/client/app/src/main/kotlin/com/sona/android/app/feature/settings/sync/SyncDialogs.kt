package com.sona.android.app.feature.settings.sync

import android.Manifest
import android.content.ClipboardManager
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import android.graphics.ImageDecoder
import android.os.Build
import android.view.ViewGroup
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.core.content.ContextCompat
import androidx.core.graphics.createBitmap
import androidx.core.graphics.set
import androidx.lifecycle.compose.LocalLifecycleOwner
import java.util.concurrent.Executors
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CameraAlt
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import com.google.zxing.BarcodeFormat
import com.google.zxing.BinaryBitmap
import com.google.zxing.DecodeHintType
import com.google.zxing.EncodeHintType
import com.google.zxing.MultiFormatReader
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.RGBLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeWriter
import com.sona.android.app.R
import com.sona.android.app.ui.component.SonaCardDefaults
import com.sona.android.application.sync.DiscoveredVaultSummary
import com.sona.android.application.sync.PairingBundle
import com.sona.android.application.sync.PairingSecretMode
import com.sona.android.application.sync.S3SyncProvider
import com.sona.android.application.sync.SyncJoinPreview
import com.sona.android.application.sync.SyncPairingInfo
import com.sona.android.application.sync.SyncPairingPayload
import com.sona.android.application.sync.SyncPreset
import com.sona.android.application.sync.SyncProviderConfig
import com.sona.android.application.sync.SyncUrlValidationError
import com.sona.android.application.sync.WebDavSyncProvider
import com.sona.android.application.sync.decodeSyncPairingToken
import com.sona.android.application.sync.isEncryptedPairingToken
import com.sona.android.application.sync.validateSyncServerUrl

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ImportPairingCodeDialog(
    onDismiss: () -> Unit,
    onApplyPairingToken: ((String) -> SyncPairingPayload?)?,
    onImported: (SyncPairingPayload) -> Unit,
    onJoinWithPairingToken: ((String, String, String?) -> Unit)? = null,
    busy: Boolean = false,
    externalError: String? = null,
) {
    val context = LocalContext.current
    val clipboard = remember(context) {
        context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
    }
    var pairingTokenInput by remember { mutableStateOf("") }
    var pairingSecretInput by remember { mutableStateOf("") }
    var overrideProviderSecretInput by remember { mutableStateOf("") }
    var pairingTokenError by remember { mutableStateOf<String?>(null) }
    val invalidTokenMessage = stringResource(R.string.sync_invalid_pairing_token)
    val qrEmptyMessage = stringResource(R.string.sync_qr_decode_empty)
    val qrFailedMessage = stringResource(R.string.sync_qr_decode_failed)
    val cameraPermissionDeniedMessage = stringResource(R.string.sync_camera_permission_denied)
    val isEncryptedV3 = remember(pairingTokenInput) { isEncryptedPairingToken(pairingTokenInput) }
    val focusManager = LocalFocusManager.current
    val keyboardController = LocalSoftwareKeyboardController.current

    var showLiveQrScanner by remember { mutableStateOf(false) }

    val qrImageLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.GetContent(),
    ) { uri ->
        if (uri == null) return@rememberLauncherForActivityResult
        val decoded = runCatching {
            val bitmap = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                ImageDecoder.decodeBitmap(ImageDecoder.createSource(context.contentResolver, uri)) { decoder, _, _ ->
                    decoder.isMutableRequired = false
                    decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
                }
            } else {
                context.contentResolver.openInputStream(uri)?.use(BitmapFactory::decodeStream)
            }
            bitmap?.let(::decodeQrCodeFromBitmap)
        }
        decoded.fold(
            onSuccess = { text ->
                if (text.isNullOrBlank()) {
                    pairingTokenError = qrEmptyMessage
                } else {
                    pairingTokenInput = text.trim()
                    pairingTokenError = null
                }
            },
            onFailure = { pairingTokenError = qrFailedMessage },
        )
    }

    var hasCameraPermission by remember {
        mutableStateOf(
            ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) ==
                PackageManager.PERMISSION_GRANTED,
        )
    }
    val cameraPermissionLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.RequestPermission(),
    ) { granted ->
        hasCameraPermission = granted
        if (granted) {
            showLiveQrScanner = true
        } else {
            pairingTokenError = cameraPermissionDeniedMessage
        }
    }

    val submitImport = {
        if (isEncryptedV3) {
            if (onJoinWithPairingToken == null) {
                pairingTokenError = invalidTokenMessage
            } else if (pairingSecretInput.isBlank()) {
                pairingTokenError = invalidTokenMessage
            } else {
                onJoinWithPairingToken(
                    pairingTokenInput.trim(),
                    pairingSecretInput,
                    overrideProviderSecretInput.takeIf { it.isNotBlank() },
                )
            }
        } else {
            val payload = onApplyPairingToken?.invoke(pairingTokenInput)
                ?: decodeSyncPairingToken(pairingTokenInput)
            if (payload != null) {
                onImported(payload)
                onDismiss()
            } else {
                pairingTokenError = invalidTokenMessage
            }
        }
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.sync_pairing_modal_title)) },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text(
                    text = stringResource(R.string.sync_pairing_modal_desc),
                    style = MaterialTheme.typography.bodySmall,
                )
                OutlinedTextField(
                    value = pairingTokenInput,
                    onValueChange = {
                        pairingTokenInput = it
                        pairingTokenError = null
                    },
                    label = { Text(stringResource(R.string.sync_pairing_token_label)) },
                    placeholder = { Text("sonasync://v3?data=...") },
                    keyboardOptions = KeyboardOptions(
                        keyboardType = KeyboardType.Uri,
                        autoCorrectEnabled = false,
                        imeAction = if (isEncryptedV3) ImeAction.Next else ImeAction.Done,
                    ),
                    keyboardActions = KeyboardActions(
                        onDone = {
                            keyboardController?.hide()
                            focusManager.clearFocus()
                            if (pairingTokenInput.isNotBlank()) submitImport()
                        },
                    ),
                    modifier = Modifier.fillMaxWidth(),
                    maxLines = 4,
                )
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    OutlinedButton(
                        onClick = {
                            val clip = clipboard?.primaryClip?.takeIf { it.itemCount > 0 }
                                ?.getItemAt(0)?.coerceToText(context)?.toString()?.trim().orEmpty()
                            if (clip.isNotEmpty()) {
                                pairingTokenInput = clip
                                pairingTokenError = null
                            }
                        },
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                    ) {
                        Icon(Icons.Rounded.ContentCopy, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(modifier = Modifier.width(4.dp))
                        Text(stringResource(R.string.sync_paste_from_clipboard))
                    }
                    OutlinedButton(
                        onClick = { qrImageLauncher.launch("image/*") },
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                    ) {
                        Icon(Icons.Rounded.Image, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(modifier = Modifier.width(4.dp))
                        Text(stringResource(R.string.sync_import_qr_image))
                    }
                    OutlinedButton(
                        onClick = {
                            if (hasCameraPermission) {
                                showLiveQrScanner = true
                            } else {
                                cameraPermissionLauncher.launch(Manifest.permission.CAMERA)
                            }
                        },
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                    ) {
                        Icon(Icons.Rounded.CameraAlt, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(modifier = Modifier.width(4.dp))
                        Text(stringResource(R.string.sync_scan_qr_camera))
                    }
                }
                if (isEncryptedV3) {
                    OutlinedTextField(
                        value = pairingSecretInput,
                        onValueChange = {
                            pairingSecretInput = it
                            pairingTokenError = null
                        },
                        label = { Text(stringResource(R.string.sync_pairing_secret_label)) },
                        visualTransformation = PasswordVisualTransformation(),
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                        keyboardOptions = KeyboardOptions(
                            keyboardType = KeyboardType.Password,
                            autoCorrectEnabled = false,
                            imeAction = ImeAction.Done,
                        ),
                    )
                    OutlinedTextField(
                        value = overrideProviderSecretInput,
                        onValueChange = { overrideProviderSecretInput = it },
                        label = { Text(stringResource(R.string.sync_pairing_override_secret_label)) },
                        visualTransformation = PasswordVisualTransformation(),
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                        keyboardOptions = KeyboardOptions(
                            keyboardType = KeyboardType.Password,
                            autoCorrectEnabled = false,
                            imeAction = ImeAction.Done,
                        ),
                    )
                }
                (pairingTokenError ?: externalError)?.let { err ->
                    Text(text = err, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
                }
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    Icon(
                        Icons.Rounded.Info,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(16.dp),
                    )
                    Text(
                        text = stringResource(
                            if (isEncryptedV3) R.string.sync_pairing_v3_security_note else R.string.sync_pairing_security_note,
                        ),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        },
        confirmButton = {
            Button(
                onClick = submitImport,
                enabled = !busy && pairingTokenInput.isNotBlank() && (!isEncryptedV3 || pairingSecretInput.isNotBlank()),
            ) {
                Text(
                    stringResource(
                        if (isEncryptedV3) R.string.sync_pairing_join_action else R.string.sync_action_import,
                    ),
                )
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_cancel))
            }
        },
    )

    if (showLiveQrScanner) {
        SyncLiveQrScannerDialog(
            onScanned = { decoded: String ->
                pairingTokenInput = decoded.trim()
                pairingTokenError = null
                showLiveQrScanner = false
            },
            onDismiss = { showLiveQrScanner = false },
        )
    }
}

@Composable
private fun SyncLiveQrScannerDialog(
    onScanned: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val cameraExecutor = remember { Executors.newSingleThreadExecutor() }
    val reader = remember {
        MultiFormatReader().apply {
            setHints(
                mapOf(
                    DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
                    DecodeHintType.TRY_HARDER to true,
                ),
            )
        }
    }
    var scanHandled by remember { mutableStateOf(false) }
    var disposed by remember { mutableStateOf(false) }
    var activeCameraProvider by remember { mutableStateOf<ProcessCameraProvider?>(null) }

    androidx.compose.runtime.DisposableEffect(Unit) {
        onDispose {
            disposed = true
            runCatching { activeCameraProvider?.unbindAll() }
            cameraExecutor.shutdown()
        }
    }

    Dialog(onDismissRequest = onDismiss) {
        Surface(
            shape = RoundedCornerShape(24.dp),
            color = MaterialTheme.colorScheme.surface,
            tonalElevation = 6.dp,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(
                modifier = Modifier.padding(18.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(
                    text = stringResource(R.string.sync_scan_qr_camera),
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                )
                Text(
                    text = stringResource(R.string.sync_scan_qr_live_hint),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(280.dp)
                        .clip(RoundedCornerShape(16.dp))
                        .background(MaterialTheme.colorScheme.surfaceContainerHighest),
                ) {
                    AndroidView(
                        factory = { ctx ->
                            val previewView = PreviewView(ctx).apply {
                                layoutParams = ViewGroup.LayoutParams(
                                    ViewGroup.LayoutParams.MATCH_PARENT,
                                    ViewGroup.LayoutParams.MATCH_PARENT,
                                )
                                scaleType = PreviewView.ScaleType.FILL_CENTER
                            }
                            val cameraProviderFuture = ProcessCameraProvider.getInstance(ctx)
                            cameraProviderFuture.addListener(
                                {
                                    if (disposed) return@addListener
                                    val cameraProvider = runCatching { cameraProviderFuture.get() }.getOrNull()
                                        ?: return@addListener
                                    activeCameraProvider = cameraProvider
                                    val preview = Preview.Builder().build().also {
                                        it.surfaceProvider = previewView.surfaceProvider
                                    }
                                    val analysis = ImageAnalysis.Builder()
                                        .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                                        .build()
                                    analysis.setAnalyzer(cameraExecutor) { imageProxy ->
                                        if (!scanHandled) {
                                            val decoded = decodeQrFromImageProxy(imageProxy, reader)
                                            if (!decoded.isNullOrBlank()) {
                                                scanHandled = true
                                                ContextCompat.getMainExecutor(ctx).execute {
                                                    onScanned(decoded)
                                                }
                                            }
                                        }
                                        imageProxy.close()
                                    }
                                    runCatching {
                                        cameraProvider.unbindAll()
                                        cameraProvider.bindToLifecycle(
                                            lifecycleOwner,
                                            CameraSelector.DEFAULT_BACK_CAMERA,
                                            preview,
                                            analysis,
                                        )
                                    }
                                },
                                ContextCompat.getMainExecutor(ctx),
                            )
                            previewView
                        },
                        modifier = Modifier.fillMaxSize(),
                    )
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.End,
                ) {
                    TextButton(onClick = onDismiss) {
                        Text(stringResource(R.string.action_cancel))
                    }
                }
            }
        }
    }
}

private fun decodeQrFromImageProxy(
    imageProxy: ImageProxy,
    reader: MultiFormatReader,
): String? {
    val plane = imageProxy.planes.firstOrNull() ?: return null
    val buffer = plane.buffer
    val data = ByteArray(buffer.remaining())
    buffer.get(data)
    val rowStride = plane.rowStride
    val width = imageProxy.width
    val height = imageProxy.height
    val yData = if (rowStride == width) {
        data
    } else {
        ByteArray(width * height).also { compact ->
            for (row in 0 until height) {
                val srcOffset = row * rowStride
                if (srcOffset + width <= data.size) {
                    System.arraycopy(data, srcOffset, compact, row * width, width)
                }
            }
        }
    }
    val source = PlanarYUVLuminanceSource(yData, width, height, 0, 0, width, height, false)
    val binaryBitmap = BinaryBitmap(HybridBinarizer(source))
    return runCatching {
        reader.decodeWithState(binaryBitmap).text
    }.also {
        reader.reset()
    }.getOrNull()
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun PairNewDeviceDialog(
    pairingInfo: SyncPairingInfo?,
    vaultId: String?,
    pairingBundle: PairingBundle? = null,
    busy: Boolean = false,
    onCreatePairingBundle: ((PairingSecretMode, Boolean, String?) -> Unit)? = null,
    onConsumePairingBundle: () -> Unit = {},
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val clipboard = remember(context) {
        context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
    }
    var secretMode by remember { mutableStateOf(PairingSecretMode.PIN) }
    var includeProviderSecret by remember { mutableStateOf(true) }
    var masterPasswordInput by remember { mutableStateOf("") }
    var copiedNotice by remember { mutableStateOf(false) }

    val displayedToken = pairingBundle?.token.orEmpty()
    val qrBitmap = remember(displayedToken) { generateQrImageBitmap(displayedToken) }

    val closeDialog = {
        onConsumePairingBundle()
        onDismiss()
    }

    AlertDialog(
        onDismissRequest = closeDialog,
        title = { Text(stringResource(R.string.sync_pair_device_modal_title)) },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text(
                    text = stringResource(R.string.sync_pair_device_desc),
                    style = MaterialTheme.typography.bodySmall,
                )

                Surface(
                    shape = SonaCardDefaults.SubGroupShape,
                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        if (pairingInfo?.providerId == "s3" || pairingInfo?.endpoint != null) {
                            pairingInfo.endpoint?.let {
                                Text(stringResource(R.string.sync_pair_summary_endpoint, it), style = MaterialTheme.typography.bodySmall)
                            }
                            pairingInfo.bucket?.let {
                                Text(stringResource(R.string.sync_pair_summary_bucket, it), style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.Medium)
                            }
                        } else {
                            pairingInfo?.serverUrl?.let {
                                Text(stringResource(R.string.sync_pair_summary_server, it), style = MaterialTheme.typography.bodySmall)
                            }
                            pairingInfo?.username?.let {
                                Text(stringResource(R.string.sync_pair_summary_username, it), style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.Medium)
                            }
                        }
                        vaultId?.let {
                            Text(stringResource(R.string.sync_pair_summary_vault, it), style = MaterialTheme.typography.bodySmall, fontFamily = FontFamily.Monospace)
                        }
                    }
                }

                if (onCreatePairingBundle != null) {
                    SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                        SegmentedButton(
                            selected = secretMode == PairingSecretMode.PIN,
                            onClick = {
                                if (secretMode != PairingSecretMode.PIN) {
                                    secretMode = PairingSecretMode.PIN
                                    onConsumePairingBundle()
                                }
                            },
                            enabled = !busy,
                            shape = SegmentedButtonDefaults.itemShape(index = 0, count = 2),
                            contentPadding = SyncSegmentedButtonContentPadding,
                            icon = {},
                        ) {
                            SyncSegmentedButtonLabel(stringResource(R.string.sync_pairing_mode_pin))
                        }
                        SegmentedButton(
                            selected = secretMode == PairingSecretMode.MASTER_PASSWORD,
                            onClick = {
                                if (secretMode != PairingSecretMode.MASTER_PASSWORD) {
                                    secretMode = PairingSecretMode.MASTER_PASSWORD
                                    onConsumePairingBundle()
                                }
                            },
                            enabled = !busy,
                            shape = SegmentedButtonDefaults.itemShape(index = 1, count = 2),
                            contentPadding = SyncSegmentedButtonContentPadding,
                            icon = {},
                        ) {
                            SyncSegmentedButtonLabel(stringResource(R.string.sync_pairing_mode_master))
                        }
                    }

                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Checkbox(
                            checked = includeProviderSecret,
                            onCheckedChange = {
                                if (includeProviderSecret != it) {
                                    includeProviderSecret = it
                                    onConsumePairingBundle()
                                }
                            },
                            enabled = !busy,
                        )
                        Text(
                            text = stringResource(R.string.sync_pairing_include_provider_secret),
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }

                    if (secretMode == PairingSecretMode.MASTER_PASSWORD) {
                        OutlinedTextField(
                            value = masterPasswordInput,
                            onValueChange = { masterPasswordInput = it },
                            label = { Text(stringResource(R.string.sync_master_password)) },
                            visualTransformation = PasswordVisualTransformation(),
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }

                    Button(
                        onClick = {
                            copiedNotice = false
                            onCreatePairingBundle(
                                secretMode,
                                includeProviderSecret,
                                if (secretMode == PairingSecretMode.MASTER_PASSWORD) masterPasswordInput else null,
                            )
                        },
                        enabled = !busy && (secretMode == PairingSecretMode.PIN || masterPasswordInput.isNotBlank()),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        if (busy) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(16.dp),
                                strokeWidth = 2.dp,
                                color = MaterialTheme.colorScheme.onPrimary,
                            )
                            Spacer(modifier = Modifier.width(8.dp))
                        }
                        Text(stringResource(R.string.sync_generate_pairing_code_btn))
                    }

                    if (secretMode == PairingSecretMode.PIN) {
                        Row(
                            verticalAlignment = Alignment.Top,
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Icon(
                                Icons.Rounded.Info,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.size(16.dp),
                            )
                            Text(
                                text = stringResource(R.string.sync_pairing_pin_ephemeral_note),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }

                pairingBundle?.pin?.let { pin ->
                    Surface(
                        shape = SonaCardDefaults.SubGroupShape,
                        color = MaterialTheme.colorScheme.primaryContainer,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(
                            modifier = Modifier.padding(12.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            Text(
                                text = stringResource(R.string.sync_pairing_pin_label),
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onPrimaryContainer,
                            )
                            Text(
                                text = pin,
                                style = MaterialTheme.typography.headlineMedium,
                                fontFamily = FontFamily.Monospace,
                                fontWeight = FontWeight.Bold,
                                color = MaterialTheme.colorScheme.onPrimaryContainer,
                            )
                        }
                    }
                }

                if (qrBitmap != null) {
                    Box(
                        modifier = Modifier.fillMaxWidth(),
                        contentAlignment = Alignment.Center,
                    ) {
                        Surface(
                            shape = RoundedCornerShape(12.dp),
                            color = MaterialTheme.colorScheme.surface,
                            modifier = Modifier
                                .background(MaterialTheme.colorScheme.surface, RoundedCornerShape(12.dp))
                                .padding(8.dp),
                        ) {
                            Image(
                                bitmap = qrBitmap,
                                contentDescription = stringResource(R.string.sync_pairing_qr_alt),
                                modifier = Modifier.size(180.dp),
                            )
                        }
                    }
                }

                if (displayedToken.isNotBlank()) {
                    OutlinedTextField(
                        value = displayedToken,
                        onValueChange = {},
                        readOnly = true,
                        label = { Text(stringResource(R.string.sync_pairing_token_label)) },
                        modifier = Modifier.fillMaxWidth(),
                        maxLines = 4,
                    )

                    Button(
                        onClick = {
                            copyToClipboard(clipboard, "Sona Pairing Code", displayedToken, sensitive = true)
                            copiedNotice = true
                        },
                    ) {
                        Icon(if (copiedNotice) Icons.Rounded.Check else Icons.Rounded.ContentCopy, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(modifier = Modifier.width(4.dp))
                        Text(stringResource(if (copiedNotice) R.string.sync_copied else R.string.sync_copy_pairing_token))
                    }
                }

                HorizontalDivider()

                Text(stringResource(R.string.sync_pair_step_1), style = MaterialTheme.typography.bodySmall)
                Text(stringResource(R.string.sync_pair_step_2), style = MaterialTheme.typography.bodySmall)
                Text(stringResource(R.string.sync_pair_step_3), style = MaterialTheme.typography.bodySmall)
            }
        },
        confirmButton = {
            TextButton(onClick = closeDialog) {
                Text(stringResource(R.string.action_close))
            }
        },
    )
}

private fun generateQrImageBitmap(content: String, sizePx: Int = 512): ImageBitmap? {
    if (content.isBlank()) return null
    return runCatching {
        val matrix = QRCodeWriter().encode(
            content,
            BarcodeFormat.QR_CODE,
            sizePx,
            sizePx,
            mapOf(EncodeHintType.MARGIN to 1),
        )
        val bitmap = createBitmap(sizePx, sizePx)
        for (x in 0 until sizePx) {
            for (y in 0 until sizePx) {
                bitmap[x, y] = if (matrix.get(x, y)) Color.BLACK else Color.WHITE
            }
        }
        bitmap.asImageBitmap()
    }.getOrNull()
}

@Composable
internal fun MultiVaultSelectionDialog(
    vaults: List<DiscoveredVaultSummary>,
    allowCreateNew: Boolean = true,
    onDismiss: () -> Unit,
    onCreateNew: () -> Unit,
    onJoinSelected: (String) -> Unit,
) {
    var selectedVaultToJoin by remember(vaults) { mutableStateOf(vaults.firstOrNull()?.vaultId ?: "default") }
    var isCreatingNew by remember(vaults, allowCreateNew) { mutableStateOf(false) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.sync_multi_vault_title)) },
        text = {
            Column(
                modifier = Modifier.selectableGroup(),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    text = stringResource(R.string.sync_multi_vault_desc),
                    style = MaterialTheme.typography.bodySmall,
                )

                vaults.forEach { v ->
                    val selected = !isCreatingNew && selectedVaultToJoin == v.vaultId
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(12.dp))
                            .selectable(
                                selected = selected,
                                role = Role.RadioButton,
                                onClick = {
                                    isCreatingNew = false
                                    selectedVaultToJoin = v.vaultId
                                },
                            )
                            .padding(horizontal = 6.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        RadioButton(
                            selected = selected,
                            onClick = null,
                        )
                        Spacer(modifier = Modifier.width(8.dp))
                        Column {
                            Text(v.vaultId, fontWeight = FontWeight.Medium, fontFamily = FontFamily.Monospace)
                            Text(
                                text = stringResource(R.string.sync_preset_value, stringResource(v.preset.labelRes())),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }

                if (allowCreateNew) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(12.dp))
                            .selectable(
                                selected = isCreatingNew,
                                role = Role.RadioButton,
                                onClick = { isCreatingNew = true },
                            )
                            .padding(horizontal = 6.dp, vertical = 6.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        RadioButton(
                            selected = isCreatingNew,
                            onClick = null,
                        )
                        Spacer(modifier = Modifier.width(8.dp))
                        Text(stringResource(R.string.sync_create_new_vault_option), fontWeight = FontWeight.Medium)
                    }
                }
            }
        },
        confirmButton = {
            Button(
                onClick = {
                    if (allowCreateNew && isCreatingNew) onCreateNew() else onJoinSelected(selectedVaultToJoin)
                },
            ) {
                Text(stringResource(if (allowCreateNew && isCreatingNew) R.string.sync_create else R.string.sync_join_selected_vault))
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_cancel))
            }
        },
    )
}

@Composable
internal fun DisconnectConfirmDialog(
    onDismiss: () -> Unit,
    onConfirm: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.sync_disconnect)) },
        text = { Text(stringResource(R.string.sync_disconnect_warning)) },
        confirmButton = {
            Button(
                onClick = onConfirm,
                colors = ButtonDefaults.buttonColors(containerColor = MaterialTheme.colorScheme.error),
            ) {
                Text(stringResource(R.string.sync_disconnect))
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_cancel))
            }
        },
    )
}

@Composable
internal fun ShrinkPresetConfirmDialog(
    targetPreset: SyncPreset,
    onDismiss: () -> Unit,
    onConfirm: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.sync_shrink_title)) },
        text = {
            Text(
                stringResource(
                    R.string.sync_shrink_confirm,
                    stringResource(targetPreset.labelRes()),
                ),
            )
        },
        confirmButton = {
            Button(onClick = onConfirm) {
                Text(stringResource(R.string.sync_apply_preset))
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_cancel))
            }
        },
    )
}

@Composable
internal fun JoinPreviewConfirmDialog(
    vaultId: String,
    preview: SyncJoinPreview,
    busy: Boolean,
    onDismiss: () -> Unit,
    onConfirm: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        title = { Text(stringResource(R.string.sync_join_preview_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(
                    text = stringResource(R.string.sync_join_preview_desc, vaultId),
                    style = MaterialTheme.typography.bodySmall,
                )
                Surface(
                    shape = SonaCardDefaults.SubGroupShape,
                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(
                        modifier = Modifier.padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            text = stringResource(R.string.sync_preview_local_ops, preview.localOperationCount.toInt()),
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        Text(
                            text = stringResource(R.string.sync_preview_remote_ops, preview.remoteOperationCount.toInt()),
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        Text(
                            text = stringResource(R.string.sync_preview_conflicts_count, preview.projectedConflictCount.toInt()),
                            style = MaterialTheme.typography.bodyMedium,
                            color = if (preview.projectedConflictCount > 0) MaterialTheme.colorScheme.tertiary else MaterialTheme.colorScheme.onSurface,
                        )
                    }
                }
            }
        },
        confirmButton = {
            Button(onClick = onConfirm, enabled = !busy) {
                Text(stringResource(R.string.sync_confirm_merge_join))
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !busy) {
                Text(stringResource(R.string.action_cancel))
            }
        },
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun RecoveryKeyBackupDialog(
    recoveryKey: String,
    onExport: (String) -> Unit,
    onAcknowledge: () -> Unit,
) {
    val context = LocalContext.current
    val clipboard = remember(context) {
        context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
    }
    var revealed by remember { mutableStateOf(true) }
    var copied by remember { mutableStateOf(false) }
    var confirmedSaved by remember { mutableStateOf(false) }
    val exportLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.CreateDocument("text/plain"),
    ) { uri ->
        uri?.let {
            confirmedSaved = true
            onExport(it.toString())
        }
    }

    AlertDialog(
        onDismissRequest = {},
        title = {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Icon(Icons.Rounded.Key, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                Text(stringResource(R.string.sync_backup_wizard_title))
            }
        },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Text(
                    text = stringResource(R.string.sync_backup_wizard_desc),
                    style = MaterialTheme.typography.bodySmall,
                )
                Surface(
                    shape = SonaCardDefaults.SubGroupShape,
                    color = MaterialTheme.colorScheme.surfaceContainerHigh,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(
                        text = if (revealed) recoveryKey else "••••••••••••••••••••••••",
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontFamily.Monospace,
                        modifier = Modifier.padding(12.dp),
                    )
                }
                FlowRow(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    OutlinedButton(onClick = { revealed = !revealed }) {
                        Icon(
                            if (revealed) Icons.Rounded.VisibilityOff else Icons.Rounded.Visibility,
                            contentDescription = null,
                            modifier = Modifier.size(16.dp),
                        )
                        Spacer(modifier = Modifier.width(4.dp))
                        Text(stringResource(if (revealed) R.string.sync_hide_key else R.string.sync_view_key))
                    }
                    OutlinedButton(
                        onClick = {
                            copyToClipboard(clipboard, "Sona Recovery Key", recoveryKey, sensitive = true)
                            copied = true
                            confirmedSaved = true
                        },
                    ) {
                        Icon(
                            if (copied) Icons.Rounded.Check else Icons.Rounded.ContentCopy,
                            contentDescription = null,
                            modifier = Modifier.size(16.dp),
                        )
                        Spacer(modifier = Modifier.width(4.dp))
                        Text(stringResource(if (copied) R.string.sync_copied else R.string.action_copy))
                    }
                    OutlinedButton(onClick = { exportLauncher.launch("sona-recovery-key.txt") }) {
                        Icon(Icons.Rounded.Download, contentDescription = null, modifier = Modifier.size(16.dp))
                        Spacer(modifier = Modifier.width(4.dp))
                        Text(stringResource(R.string.action_export))
                    }
                }
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Checkbox(
                        checked = confirmedSaved,
                        onCheckedChange = { confirmedSaved = it },
                    )
                    Text(
                        text = stringResource(R.string.sync_backup_wizard_checkbox),
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        },
        confirmButton = {
            Button(onClick = onAcknowledge, enabled = confirmedSaved) {
                Text(stringResource(R.string.sync_backup_wizard_done))
            }
        },
    )
}

@Composable
internal fun EditStorageProviderDialog(
    pairingInfo: SyncPairingInfo?,
    busy: Boolean,
    errorMessage: String? = null,
    onDismiss: () -> Unit,
    onSave: (SyncProviderConfig) -> Unit,
) {
    val isS3 = pairingInfo?.providerId == "s3" || pairingInfo?.endpoint != null
    var serverUrl by remember(pairingInfo) { mutableStateOf(pairingInfo?.serverUrl.orEmpty()) }
    var webDavRoot by remember(pairingInfo) { mutableStateOf(pairingInfo?.remoteRoot ?: "Sona") }
    var username by remember(pairingInfo) { mutableStateOf(pairingInfo?.username.orEmpty()) }
    var webDavPassword by remember { mutableStateOf("") }

    var s3Endpoint by remember(pairingInfo) { mutableStateOf(pairingInfo?.endpoint.orEmpty()) }
    var s3Region by remember(pairingInfo) { mutableStateOf(pairingInfo?.region ?: "us-east-1") }
    var s3Bucket by remember(pairingInfo) { mutableStateOf(pairingInfo?.bucket.orEmpty()) }
    var s3Root by remember(pairingInfo) { mutableStateOf(pairingInfo?.remoteRoot ?: "sona") }
    var s3AccessKeyId by remember(pairingInfo) { mutableStateOf(pairingInfo?.accessKeyId.orEmpty()) }
    var s3SecretKey by remember { mutableStateOf("") }
    var s3ForcePathStyle by remember(pairingInfo) { mutableStateOf(pairingInfo?.forcePathStyle ?: false) }
    var validationErrorRes by remember { mutableStateOf<Int?>(null) }
    var submitted by remember { mutableStateOf(false) }

    LaunchedEffect(submitted, busy, errorMessage) {
        if (submitted && !busy && errorMessage == null) {
            submitted = false
            onDismiss()
        }
    }

    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        title = { Text(stringResource(R.string.sync_edit_storage_title)) },
        text = {
            Column(
                modifier = Modifier.verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                if (isS3) {
                    OutlinedTextField(
                        value = s3Endpoint,
                        onValueChange = { s3Endpoint = it; validationErrorRes = null; submitted = false },
                        label = { Text(stringResource(R.string.sync_s3_endpoint)) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = s3Region,
                        onValueChange = { s3Region = it; validationErrorRes = null; submitted = false },
                        label = { Text(stringResource(R.string.sync_s3_region)) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = s3Bucket,
                        onValueChange = { s3Bucket = it; validationErrorRes = null; submitted = false },
                        label = { Text(stringResource(R.string.sync_s3_bucket)) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = s3Root,
                        onValueChange = { s3Root = it; validationErrorRes = null; submitted = false },
                        label = { Text(stringResource(R.string.sync_remote_root)) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = s3AccessKeyId,
                        onValueChange = { s3AccessKeyId = it; validationErrorRes = null; submitted = false },
                        label = { Text(stringResource(R.string.sync_s3_access_key_id)) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = s3SecretKey,
                        onValueChange = { s3SecretKey = it; validationErrorRes = null; submitted = false },
                        label = { Text(stringResource(R.string.sync_s3_secret_access_key)) },
                        visualTransformation = PasswordVisualTransformation(),
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            text = stringResource(R.string.sync_s3_force_path_style),
                            style = MaterialTheme.typography.bodySmall,
                        )
                        Switch(checked = s3ForcePathStyle, onCheckedChange = { s3ForcePathStyle = it })
                    }
                } else {
                    OutlinedTextField(
                        value = serverUrl,
                        onValueChange = { serverUrl = it; validationErrorRes = null; submitted = false },
                        label = { Text(stringResource(R.string.sync_server_url)) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = webDavRoot,
                        onValueChange = { webDavRoot = it; validationErrorRes = null; submitted = false },
                        label = { Text(stringResource(R.string.sync_remote_root)) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = username,
                        onValueChange = { username = it; validationErrorRes = null; submitted = false },
                        label = { Text(stringResource(R.string.sync_username)) },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    OutlinedTextField(
                        value = webDavPassword,
                        onValueChange = { webDavPassword = it; validationErrorRes = null; submitted = false },
                        label = { Text(stringResource(R.string.sync_provider_password)) },
                        visualTransformation = PasswordVisualTransformation(),
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                validationErrorRes?.let { err ->
                    Text(
                        text = stringResource(err),
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                if (submitted && !busy && !errorMessage.isNullOrBlank()) {
                    Text(
                        text = errorMessage,
                        color = MaterialTheme.colorScheme.error,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
        },
        confirmButton = {
            Button(
                enabled = !busy,
                onClick = {
                    val urlCheck = validateSyncServerUrl(if (isS3) s3Endpoint else serverUrl)
                    val err = when {
                        isS3 && (s3Endpoint.isBlank() || s3Bucket.isBlank() || s3Region.isBlank() || s3AccessKeyId.isBlank() || s3SecretKey.isBlank()) ->
                            R.string.sync_validation_fill_all
                        !isS3 && (serverUrl.isBlank() || webDavRoot.isBlank() || username.isBlank() || webDavPassword.isBlank()) ->
                            R.string.sync_validation_fill_all
                        !urlCheck.valid && (urlCheck.error == SyncUrlValidationError.HTTP_NOT_LOCAL || urlCheck.error == SyncUrlValidationError.UNSUPPORTED_SCHEME) ->
                            R.string.sync_error_https_required
                        !urlCheck.valid -> R.string.sync_error_invalid_url
                        else -> null
                    }
                    if (err != null) {
                        validationErrorRes = err
                        return@Button
                    }
                    val config = if (isS3) {
                        S3SyncProvider(
                            endpoint = s3Endpoint.trim(),
                            region = s3Region.trim(),
                            bucket = s3Bucket.trim(),
                            remoteRoot = s3Root.trim(),
                            accessKeyId = s3AccessKeyId.trim(),
                            secretAccessKey = s3SecretKey,
                            forcePathStyle = s3ForcePathStyle,
                        )
                    } else {
                        WebDavSyncProvider(
                            serverUrl = serverUrl.trim(),
                            remoteRoot = webDavRoot.trim(),
                            username = username.trim(),
                            password = webDavPassword,
                        )
                    }
                    submitted = true
                    onSave(config)
                },
            ) {
                Text(stringResource(R.string.action_save))
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss, enabled = !busy) {
                Text(stringResource(R.string.action_cancel))
            }
        },
    )
}

internal fun decodeQrCodeFromBitmap(bitmap: Bitmap): String? = runCatching {
    val softwareBitmap = if (bitmap.config == Bitmap.Config.ARGB_8888) {
        bitmap
    } else {
        bitmap.copy(Bitmap.Config.ARGB_8888, false)
    }
    val width = softwareBitmap.width
    val height = softwareBitmap.height
    val pixels = IntArray(width * height)
    softwareBitmap.getPixels(pixels, 0, width, 0, 0, width, height)
    val source = RGBLuminanceSource(width, height, pixels)
    val binaryBitmap = BinaryBitmap(HybridBinarizer(source))
    val hints = mapOf(
        DecodeHintType.POSSIBLE_FORMATS to listOf(BarcodeFormat.QR_CODE),
        DecodeHintType.TRY_HARDER to true,
    )
    MultiFormatReader().decode(binaryBitmap, hints).text
}.getOrNull()
