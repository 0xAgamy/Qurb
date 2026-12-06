package org.qurb.spike.blepeer

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.Checkbox
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/** Root composable: permissions, tabs, and the share action wired by [MainActivity]. */
@Composable
fun QurbSpikeApp(controller: BlePeerController, onShare: () -> Unit) {
    val launcher = rememberLauncherForActivityResult(
        ActivityResultContracts.RequestMultiplePermissions(),
    ) { controller.refreshPermissions() }
    var tab by remember { mutableStateOf(0) }

    Column(Modifier.fillMaxSize()) {
        Text(
            "Qurb BLE peer - spike S1",
            style = MaterialTheme.typography.titleLarge,
            modifier = Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 8.dp),
        )

        if (controller.missingPermissions.isNotEmpty()) {
            PermissionCard(controller) {
                launcher.launch(Permissions.required().toTypedArray())
            }
        }

        if (!controller.locationServicesEnabled) {
            Text(
                "Location services are off. Android 11 and older return no LE scan results without them.",
                color = MaterialTheme.colorScheme.error,
                fontSize = 12.sp,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
            )
        }

        TabRow(selectedTabIndex = tab) {
            Tab(selected = tab == 0, onClick = { tab = 0 }, text = { Text("Advertise") })
            Tab(selected = tab == 1, onClick = { tab = 1 }, text = { Text("Scan") })
        }

        if (tab == 0) AdvertiseTab(controller) else ScanTab(controller, onShare)
    }
}

@Composable
private fun PermissionCard(controller: BlePeerController, onGrant: () -> Unit) {
    Card(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
        Column(Modifier.padding(12.dp)) {
            Text("Bluetooth permissions", style = MaterialTheme.typography.titleMedium)
            Text(
                "Missing: " + controller.missingPermissions.joinToString { Permissions.shortName(it) },
                fontSize = 12.sp,
            )
            Spacer(Modifier.height(8.dp))
            Button(onClick = onGrant) { Text("Grant") }
        }
    }
}

@Composable
private fun AdvertiseTab(controller: BlePeerController) {
    var layout by remember { mutableStateOf(Layout.SERVICE_DATA_KEY) }
    var payloadHex by remember { mutableStateOf("") }
    var extended by remember { mutableStateOf(false) }
    var mode by remember { mutableStateOf(AdvMode.LOW_LATENCY) }
    var legacyPower by remember { mutableStateOf(LegacyTxPower.MEDIUM) }
    var extendedPower by remember { mutableStateOf("") }
    var includeTxPower by remember { mutableStateOf(false) }
    var connectable by remember { mutableStateOf(true) }

    Column(
        Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
    ) {
        SectionTitle("Layout")
        Layout.entries.forEach { option ->
            Row(verticalAlignment = Alignment.CenterVertically) {
                RadioButton(selected = layout == option, onClick = { layout = option })
                Text(option.label, modifier = Modifier.padding(start = 4.dp))
            }
        }

        OutlinedTextField(
            value = payloadHex,
            onValueChange = { payloadHex = it },
            label = { Text("Service data (hex)") },
            supportingText = {
                Text(
                    if (layout == Layout.UUID_LIST) {
                        "Layout 2 must stay empty: the UUID goes in the service-UUID list."
                    } else {
                        "Grow this one byte at a time to find the ceiling; whitespace and ':' are ignored."
                    },
                )
            },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )

        Spacer(Modifier.height(8.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            Switch(
                checked = extended,
                onCheckedChange = { extended = it },
                enabled = controller.capabilities.extendedAdvertising,
            )
            Text("Extended advertising (legacy mode off)", modifier = Modifier.padding(start = 8.dp))
        }
        if (!controller.capabilities.extendedAdvertising) {
            Text(
                "isLeExtendedAdvertisingSupported = false on this device",
                fontSize = 12.sp,
                color = MaterialTheme.colorScheme.error,
            )
        }

        if (extended) {
            SectionTitle("TX power (extended)")
            OutlinedTextField(
                value = extendedPower,
                onValueChange = { extendedPower = it },
                label = { Text("dBm, blank = stack default") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
        } else {
            SectionTitle("Advertise mode")
            OptionChips(
                labels = AdvMode.entries.map { it.label },
                selectedIndex = mode.ordinal,
                onSelect = { mode = AdvMode.entries[it] },
            )
            SectionTitle("TX power level")
            OptionChips(
                labels = LegacyTxPower.entries.map { it.label },
                selectedIndex = legacyPower.ordinal,
                onSelect = { legacyPower = LegacyTxPower.entries[it] },
            )
        }

        Spacer(Modifier.height(8.dp))
        CheckRow(
            checked = includeTxPower,
            label = "Include TX power level in the advertisement (uses payload bytes)",
            onChange = { includeTxPower = it },
        )
        CheckRow(
            checked = connectable,
            label = "Connectable",
            onChange = { connectable = it },
        )

        Spacer(Modifier.height(12.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(
                onClick = {
                    controller.startAdvertising(
                        AdvertiseConfig(
                            layout = layout,
                            payloadHex = payloadHex,
                            extended = extended,
                            mode = mode,
                            legacyTxPower = legacyPower,
                            extendedTxPowerDbm = extendedPower,
                            includeTxPowerLevel = includeTxPower,
                            connectable = connectable,
                        ),
                    )
                },
                enabled = !controller.advertising,
            ) { Text("Start advertising") }
            OutlinedButton(
                onClick = { controller.stopAdvertising() },
                enabled = controller.advertising,
            ) { Text("Stop") }
        }

        Spacer(Modifier.height(8.dp))
        Text("Status: ${controller.advertiseStatus}", fontFamily = FontFamily.Monospace, fontSize = 12.sp)
        controller.advertiseLog.takeLast(6).forEach {
            Text(it, fontFamily = FontFamily.Monospace, fontSize = 11.sp)
        }

        SectionTitle("Adapter capabilities")
        CapabilityText(controller)
        Text(
            "Service UUID: $SPIKE_SERVICE_UUID",
            fontFamily = FontFamily.Monospace,
            fontSize = 11.sp,
        )
    }
}

@Composable
private fun ScanTab(controller: BlePeerController, onShare: () -> Unit) {
    var mode by remember { mutableStateOf(ScanMode.UNFILTERED) }
    var dataHex by remember { mutableStateOf("") }
    var maskHex by remember { mutableStateOf("") }

    Column(
        Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
    ) {
        SectionTitle("Filter")
        ScanMode.entries.forEach { option ->
            Row(verticalAlignment = Alignment.CenterVertically) {
                RadioButton(selected = mode == option, onClick = { mode = option })
                Text(option.label, modifier = Modifier.padding(start = 4.dp))
            }
        }

        if (mode == ScanMode.SERVICE_DATA) {
            OutlinedTextField(
                value = dataHex,
                onValueChange = { dataHex = it },
                label = { Text("Service data to match (hex)") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
            OutlinedTextField(
                value = maskHex,
                onValueChange = { maskHex = it },
                label = { Text("Mask (hex, blank = exact match)") },
                singleLine = true,
                modifier = Modifier.fillMaxWidth(),
            )
        }

        Spacer(Modifier.height(12.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(
                onClick = { controller.startScan(ScanConfig(mode, dataHex, maskHex)) },
                enabled = !controller.scanning,
            ) { Text("Start scan") }
            OutlinedButton(
                onClick = { controller.stopScan() },
                enabled = controller.scanning,
            ) { Text("Stop") }
        }

        Text(
            "Android throttles scan starts (about 5 per 30 s per app); failures are logged " +
                "with their SCAN_FAILED_* codes.",
            fontSize = 12.sp,
            modifier = Modifier.padding(top = 8.dp),
        )
        Text("Status: ${controller.scanStatus}", fontFamily = FontFamily.Monospace, fontSize = 12.sp)
        controller.scanLog.takeLast(6).forEach {
            Text(it, fontFamily = FontFamily.Monospace, fontSize = 11.sp)
        }

        SectionTitle("Adapter capabilities")
        CapabilityText(controller)

        SectionTitle("Results (newest first)")
        if (controller.devices.isEmpty()) {
            Text("nothing yet", fontSize = 12.sp)
        }
        controller.devices.take(30).forEach { DeviceCard(it) }

        SectionTitle("Capture")
        OutlinedButton(
            onClick = onShare,
            enabled = controller.capturePath != null,
        ) { Text("Share capture") }
        Text(
            controller.capturePath ?: "the capture file is created with the first logged event",
            fontFamily = FontFamily.Monospace,
            fontSize = 11.sp,
        )
    }
}

@Composable
private fun DeviceCard(row: DeviceRow) {
    Text(
        "${row.ts}  ${row.address}  ${row.rssi} dBm",
        fontFamily = FontFamily.Monospace,
        fontSize = 11.sp,
    )
    Text("name: ${row.name ?: "-"}", fontSize = 11.sp)
    if (row.uuids.isNotEmpty()) {
        Text("uuids: ${row.uuids.joinToString()}", fontSize = 11.sp)
    }
    if (row.serviceData.isNotEmpty()) {
        Text(
            "service_data: " +
                row.serviceData.entries.joinToString { "${it.key}=${it.value}" },
            fontSize = 11.sp,
        )
    }
    Spacer(Modifier.height(6.dp))
}

@Composable
private fun CapabilityText(controller: BlePeerController) {
    val caps = controller.capabilities
    Text(
        "adapter=${caps.hasAdapter} enabled=${caps.adapterEnabled} " +
            "advertiser=${caps.hasAdvertiser} " +
            "isMultipleAdvertisementSupported=${caps.multipleAdvertisement} " +
            "isLeExtendedAdvertisingSupported=${caps.extendedAdvertising} " +
            "isLe2MPhySupported=${caps.le2mPhy} " +
            "isLeCodedPhySupported=${caps.leCodedPhy}",
        fontFamily = FontFamily.Monospace,
        fontSize = 11.sp,
    )
}

@Composable
private fun SectionTitle(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.titleMedium,
        modifier = Modifier.padding(top = 16.dp, bottom = 4.dp),
    )
}

@Composable
private fun OptionChips(labels: List<String>, selectedIndex: Int, onSelect: (Int) -> Unit) {
    Row(
        Modifier.horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        labels.forEachIndexed { index, label ->
            FilterChip(
                selected = index == selectedIndex,
                onClick = { onSelect(index) },
                label = { Text(label) },
            )
        }
    }
}

@Composable
private fun CheckRow(checked: Boolean, label: String, onChange: (Boolean) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Checkbox(checked = checked, onCheckedChange = onChange)
        Text(label, fontSize = 12.sp)
    }
}
