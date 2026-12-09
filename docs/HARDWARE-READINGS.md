# Hardware readings without a driver

Question: can Pulse read the graphics card temperature (AMD ADLX) and NVMe drive health and temperature (IOCTL_STORAGE_QUERY_PROPERTY) with no kernel driver and no administrator rights?
Answer: yes to both.
Measured on the owner's PC on 2026-12-08 with the probe in `research/hw-probe` (branch `research/hw-probe`, draft pull request #22), run not elevated (the probe prints `elevated: false`).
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

## 3. How Pulse reads them

The readings crate (`crates/pulse-readings`) puts these figures in the snapshot for the Graphics, Drives and Network cards: `Snapshot::gpu_detail`, `drive_detail` and `net_detail`.
Every figure here is read only while the panel is open, so a hidden Pulse does none of this work.

- Graphics temperature (`src/adlx.rs`): a worker thread of its own loads `amdadlx64.dll` with `LoadLibraryExW` from System32 the first time the open panel asks, and does every ADLX call.
  The reader thread sends it a request and takes the newest answer, waiting at most 20 ms (150 ms for a new worker's first answer), so a slow or hung driver call never stalls the reader.
  An answer older than 5 seconds is dropped, so a stuck driver shows "no temperature", never an old one.
  When the library is missing or no card answers, the worker says so once and the library is never loaded again in that run: on a PC without an AMD card the temperature is simply `None`.
  The worker releases every ADLX object, calls `ADLXTerminate` and frees the library half a minute after the last request, as AMD's own helper does.
  ADLX's cards are matched to the adapter list by name, in order among cards of the same name.
  The built-in Radeon's `GPUPower` is never read.
- Whether a card is built in comes from ADLX's GPU type (AMD only), and the shared memory it uses from the `\GPU Adapter Memory(*)\Shared Usage` counter, opened the first time the panel asks.
- Drives (`src/health.rs`): the drive's volume (`\\.\C:`) is opened with no access rights and asked for its disk number (`IOCTL_STORAGE_GET_DEVICE_NUMBER`), then that disk for its descriptor (bus type and model) and its seek penalty (`StorageDeviceSeekPenaltyProperty`, 7: none means solid state), once per drive.
  A volume spread over several disks answers no single number, so its bus, model and health stay `None`.
  For an NVMe disk the health log is read at most every 5 seconds, namespace 0 first.
- Network adapters (`src/perf.rs`, `src/net.rs`): the same `GetIfTable2` call as the totals, now listing every physical Ethernet and Wi-Fi adapter, connected or not, with its alias, description and own byte rate.
  Bluetooth network connections, virtual adapters and filter interfaces are left out.
- Wi-Fi signal (`src/wlan.rs`): `wlanapi.dll` is loaded from System32 only when a connected Wi-Fi adapter is shown, and asked for `wlan_intf_opcode_rssi` (dBm) for that adapter's GUID.
  Pulse never asks for `wlan_intf_opcode_current_connection`: since Windows 11 24H2 that query needs location consent and makes Windows show a location prompt to an app without it ([Microsoft's note](https://learn.microsoft.com/en-us/windows/win32/nativewifi/wi-fi-access-location-changes)).
  The RSSI query is not on Microsoft's list of affected calls, but it has not been tried on a PC with a connected Wi-Fi adapter yet.

Measured in the app's reader on the owner's PC on 2026-12-08 (release build, not elevated, `live_card_details` and `live_detail_costs` with `PULSE_LIVE_TESTS=1`):

| Reading | Value read | Cost |
|---|---|---|
| RX 7800 XT temperature and hotspot | 52 C, 69 C, discrete, 177 MB shared | ADLX read 0.12 ms median (0.25 max) on the worker |
| Built-in Radeon(TM) Graphics temperature | 46 C, no hotspot, built in, 3 MB shared | (same read) |
| First ADLX answer (load, start, first read) | | 54 ms on the worker, once per panel opening after an unload |
| Graphics detail on the reader (shared counter, taking the answer) | | 0.19 ms median |
| C: disk (identify) | Samsung SSD 990 PRO 2TB, NVMe, solid state | 0.02 ms, once per drive |
| C: NVMe health | 18 % life used, 40 C, 100 % spare (threshold 10 %), no warning, 0 media errors | 0.33 ms median (open, read, close), at most every 5 s |
| Adapters | Ethernet "Realtek Gaming 2.5GbE Family Controller" connected; Wi-Fi "Realtek 8852CE WiFi 6E PCI-E NIC" not connected | drives and network together 1.45 ms open, 1.44 ms hidden |

Memory: loading ADLX added 6.4 MB to the working set and 2.3 MB of private memory; after the worker unloaded it, 2.6 MB and 0.5 MB of that remained (system libraries ADLX pulled in stay loaded).

Not checked yet: a card that is not AMD on a real PC (CI, which has none, passes with no temperature), USB enclosures and SATA drives, several NVMe drives, a connected Wi-Fi adapter, and any of it during a full-screen game.

## The probe

`research/hw-probe`, on the branch `research/hw-probe`, is a standalone Rust program (its own empty `[workspace]`, so it is not part of the Pulse workspace and the app's source is untouched).
It depends on `windows-sys` only.
Build and run it on Windows, not elevated:

```
cargo build --release --manifest-path research/hw-probe/Cargo.toml
research\hw-probe\target\release\hw-probe.exe [adlx|nvme|all]
```
