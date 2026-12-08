# Hardware readings without a driver

Question: can Pulse read the graphics card temperature (AMD ADLX) and NVMe drive health and temperature (IOCTL_STORAGE_QUERY_PROPERTY) with no kernel driver and no administrator rights?
Answer: yes to both.
Measured on the owner's PC on 2026-12-08 with the probe in `research/hw-probe`, run not elevated (the probe prints `elevated: false`).
The probe only reads.
It opens no window and changes no setting.
CPU temperature is out of scope: it needs a kernel driver (the ACPI thermal zone reads a constant 290 K).

Machine: Ryzen 7 9700X, Radeon RX 7800 XT, built-in AMD Radeon Graphics, one Samsung SSD 990 PRO 2TB (the only physical disk).

## 1. Graphics card temperature through ADLX: yes

Both cards report, with no elevation.

| Card | Type | Temperature | Hotspot | Other values that read |
|---|---|---|---|---|
| AMD Radeon RX 7800 XT | discrete, 16368 MB | 44 C | 59 to 60 C | usage, clock, fan (0 rpm, fan stop at idle), VRAM used (2899 MB) |
| AMD Radeon(TM) Graphics | integrated, 512 MB | 42 C | not supported (rc 12) | usage, clock, VRAM used; fan not supported (rc 12) |

Notes on the other values:

- The RX 7800 XT returned `GPUPower` as not supported (rc 12) on this driver.
  The integrated card returned 80 to 119 W for `GPUPower`, which is clearly the whole APU package and not the iGPU alone, so do not show it as graphics power.
- Clock speed reads low (32 to 172 MHz on the discrete card) because the card was idle.
- Temperature is a double in degrees Celsius with whole-degree resolution.

Interface and version:

- `amdadlx64.dll` from System32, loaded with `LoadLibraryW("amdadlx64.dll")`.
- The driver's ADLX is 1.5.0.124 (`ADLXQueryFullVersion` returns 0x100050000007c, `ADLXQueryVersion` returns "1.5").
- `ADLXInitialize2` with the header version 2.0.0.125 (0x200000000007d, from GPUOpen ADLX 2.0.0.125 headers) succeeded.
  A newer-than-driver version number is accepted, so the app does not need to match the driver's version exactly.
- `ADLXInitialize`, `ADLXInitialize2`, `ADLXQueryFullVersion`, `ADLXQueryVersion` and `ADLXTerminate` are all exported.

Calls that worked, in order (ADLX is a C++ vtable API, so each call is a slot index; there is no import library to link, only `GetProcAddress` for the init functions):

1. `ADLXInitialize2(version, &system, &mapping)` returns 0 (ADLX_OK).
2. `IADLXSystem::GetGPUs(&list)` (system slot 1; IADLXSystem has no Acquire/Release/QueryInterface prefix).
3. `IADLXGPUList::Size()` (slot 3) returns 2.
4. `IADLXGPUList::At(i, &gpu)` is slot 11, the typed overload `At(uint, IADLXGPU**)`.
   Slot 7, the untyped `IADLXList::At`, returns 6 (ADLX_UNKNOWN_INTERFACE), which was the one trap.
5. `IADLXGPU::Name` (slot 7), `Type` (slot 5), `TotalVRAM` (slot 11).
6. `IADLXSystem::GetPerformanceMonitoringServices(&pm)` (system slot 9).
7. `IADLXPerformanceMonitoringServices::GetCurrentGPUMetrics(gpu, &metrics)` (slot 18).
8. `IADLXGPUMetrics::GPUTemperature(&double)` (slot 7); `GPUHotspotTemperature` is slot 8, `GPUUsage` 4, `GPUClockSpeed` 5, `GPUPower` 9, `GPUFanSpeed` 11, `GPUVRAM` 12.
9. `Release()` (slot 1) on the metrics object after each read, then `ADLXTerminate()`.

`StartPerformanceMetricsTracking` is not needed: `GetCurrentGPUMetrics` returned the same temperatures before and after tracking was started.

Timing:

- Loading the DLL and `ADLXInitialize2`: 20 to 40 ms once.
  The first metrics read after init took 23 ms on the integrated card (it wakes the sampler), then 0.1 ms.
- One temperature read (metrics call, `GPUTemperature`, release): median 0.03 ms on the integrated card and 0.05 ms on the discrete card (50 reads each).

Failure modes seen: none on this machine.
Not checked: behavior while a full-screen game is running, an AMD driver update or reset while Pulse holds the interface, a PC without an AMD card (the DLL is then absent or `ADLXInitialize2` fails, so the reader must treat any failure as "no reading"), and older drivers whose vtables are shorter than the headers.

## 2. NVMe health and temperature: yes

Works with a handle opened with zero desired access, not elevated.

| Drive | Temperature | Percentage used | Available spare | Critical warning |
|---|---|---|---|---|
| Samsung SSD 990 PRO 2TB (`\\.\PhysicalDrive0`) | 36 C composite (sensor 1 36 C, sensor 2 44 C) | 18 % | 100 % (threshold 10 %) | none (0x00) |

More fields in the same 512-byte log page, all read: data written 189.83 TB, data read 511.08 TB, 303 power cycles, 15998 power-on hours, 62 unsafe shutdowns, 0 media errors, 0 minutes over the warning or critical temperature.

Calls that worked:

1. `CreateFileW("\\.\PhysicalDrive0", 0, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, 0, NULL)` with desired access 0.
2. `DeviceIoControl(h, IOCTL_STORAGE_QUERY_PROPERTY, ...)` with `STORAGE_PROPERTY_QUERY { PropertyId = StorageDeviceProperty (0), QueryType = PropertyStandardQuery (0) }` to read the descriptor: `BusType` (offset 28) is 17 for NVMe, and the vendor and product strings give the model name.
3. `DeviceIoControl(h, IOCTL_STORAGE_QUERY_PROPERTY, ...)` with `PropertyId = StorageDeviceProtocolSpecificProperty (50)`, `QueryType = PropertyStandardQuery`, then a `STORAGE_PROTOCOL_SPECIFIC_DATA` of `ProtocolType = ProtocolTypeNvme (3)`, `DataType = NVMeDataTypeLogPage (2)`, `ProtocolDataRequestValue = 0x02` (health information log page), `ProtocolDataRequestSubValue = 0` (namespace id), `ProtocolDataOffset = 40`, `ProtocolDataLength = 512`.
   The output is a `STORAGE_PROTOCOL_DATA_DESCRIPTOR` (8 bytes) followed by the specific data (40 bytes), then the 512-byte log page.
4. Parse the log page: byte 0 critical warning, bytes 1 to 2 composite temperature in kelvin (minus 273 for Celsius), byte 3 available spare, byte 4 spare threshold, byte 5 percentage used, bytes 32 to 47 data units read, 48 to 63 data units written (units of 512000 bytes), 112 power cycles, 128 power-on hours, 144 unsafe shutdowns, 160 media errors, 200 to 215 temperature sensors 1 to 8 in kelvin.

What failed first, and the fix:

- `ProtocolDataRequestSubValue = 0xFFFFFFFF` (the "all namespaces" id) returned error 0x45D (ERROR_IO_DEVICE) on the 990 PRO.
  Namespace id 0 worked.
  The probe tries 0xFFFFFFFF, 0 and 1 in that order; the app should try 0 first.

Timing (50 reads each):

- One read on an already open handle: median 0.35 ms (min 0.28, max 0.55).
- A full open, read and close cycle: median 0.43 ms (min 0.32, max 0.53).

The drive was only queried, never written, so reading does not wake or load it in any lasting way.
Only one physical disk exists on this PC (`Get-PhysicalDisk`), so multiple drives, SATA drives and USB enclosures were not tested.
A drive behind a RAID or storage-spaces layer, or a non-Samsung NVMe controller, may answer differently.
Not checked: a drive that is asleep or in a low power state, and the same read while a game is loading from the drive.

## The probe

`research/hw-probe` is a standalone Rust program (its own empty `[workspace]`, so it is not part of the Pulse workspace and the app's source is untouched).
It depends on `windows-sys` only.
Build and run it on Windows, not elevated:

```
cargo build --release --manifest-path research/hw-probe/Cargo.toml
research\hw-probe\target\release\hw-probe.exe [adlx|nvme|all]
```
