package org.qurb.spike.blepeer

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.location.LocationManager
import android.os.Build

/** Runtime permission rules for BLE, split at Android 12 (API 31). */
object Permissions {

    private val isAtLeastS: Boolean get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S

    fun required(): List<String> = if (isAtLeastS) {
        listOf(
            Manifest.permission.BLUETOOTH_SCAN,
            Manifest.permission.BLUETOOTH_ADVERTISE,
            Manifest.permission.BLUETOOTH_CONNECT,
        )
    } else {
        listOf(Manifest.permission.ACCESS_FINE_LOCATION)
    }

    fun granted(context: Context, permission: String): Boolean =
        context.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED

    fun missing(context: Context): List<String> = required().filterNot { granted(context, it) }

    fun shortName(permission: String): String = permission.substringAfterLast('.')

    /**
     * Android 11 and older only return LE scan results while location services are on. Android 12
     * and newer do not need location at all, so this reports `true` there.
     */
    fun locationServicesEnabled(context: Context): Boolean {
        if (isAtLeastS) return true
        val manager = context.getSystemService(Context.LOCATION_SERVICE) as? LocationManager
            ?: return false
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            manager.isLocationEnabled
        } else {
            manager.isProviderEnabled(LocationManager.GPS_PROVIDER) ||
                manager.isProviderEnabled(LocationManager.NETWORK_PROVIDER)
        }
    }
}
