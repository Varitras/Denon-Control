<#
.SYNOPSIS
Reads everything a Denon or Marantz AV receiver tells over the network into
one JSON file, to help support a model the project has no access to.

.DESCRIPTION
Asks the receiver over Telnet (port 23), its HTTP interface (8080), the
Web Control setup pages (11080 or 10443), UPnP (60006: the description and
whether Bluetooth headphones are connected), HEOS (1255) and Dirac Live
(8090). Only reads: every Telnet line ends in "?" and HTTP only fetches
pages and asks "Get" commands. Of the setup pages, the older Web Control (10443) is asked for the pages its own menus
offer, without quick select, firmware, usage data, lock, save/load, reset,
diagnostics, remote ID and Crestron entries, plus a fixed set of global
pages; the newer one (11080) for a fixed list without diagnostics,
firmware, usage data, lock, quick select, save/load and the print pages.

These are replaced with [redacted] or a placeholder: serial numbers, MAC
addresses, private IP addresses, e-mail addresses, the Wi-Fi name, user
names of music services, HEOS player and group numbers, and the names of
the receiver, its zones, sources, quick selects and Dirac filters. A name can also turn up
in an answer that does not mark it as a name: the scan replaces the copies
it recognizes, but can miss some, above all names shorter than four
characters. Look through the file before you share it.

The file starts with a list of Denon Control's functions and whether the
receiver told their values. "no answer" can also mean that a function does
not apply right now or that the receiver is in standby. Whether a function
can be changed is not tried. A second list names what the project does not
know yet: lines nobody asked for, functions, commands and menu entries.
Nothing is guessed or tried to find more.

Close Denon Control and other control apps first: some receivers accept
only one Telnet connection. The scan stops when someone switches the
receiver or a zone on or off, or changes the main zone's source, volume
or mute, and keeps what it read so far. It never replaces an existing
file.

Runs on the PowerShell that comes with Windows (5.1) and on PowerShell 7,
also on Linux. denon_scan.tests.ps1 checks it offline.
#>
param(
    # Not mandatory: Enter alone at the prompt gets a plain message below.
    [string]$HostName = '',
    [string]$OutFile = ("denon_scan_{0:yyyyMMdd_HHmmss}.json" -f (Get-Date)),
    [int]$TelnetPort = 23,
    [int]$HttpPort = 8080,
    [int]$UpnpPort = 60006,
    [int]$HeosPort = 1255,
    [int]$DiracPort = 8090,
    [int]$WebControlPort = 11080,
    [int]$OldWebControlPort = 10443,
    # The older Web Control speaks HTTPS; the offline tests serve it as HTTP.
    [string]$OldWebControlScheme = 'https',
    # Pauses between setup pages; the older web server hangs when rushed.
    [int]$OldPagePauseMs = 2000,
    [int]$NewPagePauseMs = 1000
)

Set-StrictMode -Version 3
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Net.Http

$Redacted = '[redacted]'

# -- what is asked -------------------------------------------------------------

# A selection of the queries the project knows, each answered without changing anything.
$TelnetQueries = @(
    'ZM?', 'Z2?', 'Z3?', 'SI?', 'SPPR ?', 'MV?', 'MS?', 'PSDIRAC ?', 'SSPRS ?', 'PSBSC ?', 'OPDLS ?', 'PCDIRAC ?',
    'PCBSC ?', 'PCVPM ?', 'PCSCH ?', 'VSVPM ?', 'VSSCH ?', 'MNZST?', 'SSIPM ?', 'SSHDC ?', 'SS48K ?', 'MNMEN ?',
    'OPALS ?', 'SSALS ?', 'SV?', 'OPVSE ?', 'SSOSD ?', 'SSHOS ?', 'SSPTSLST ?', 'SSTO1 ?', 'SSTO2 ?', 'TR?',
    'SSVDO ?', 'SSVCTZMA ?', 'SSVCTZ2S ?', 'SSBEL ?', 'SSSCO ?', 'SSLDS ?', 'SSDSS ?', 'SSAUSCHS ?', 'SSLFL ?',
    'SSSWO ?', 'SSPAA ?', 'CVTTR ?', 'SSAEQLRS ?', 'SSGEQSPS ?', 'SSLAN ?', 'SSTIZ ?', 'SYMODTUN ?', 'NSARA ?', 'NSNST ?',
    'NSSPO ?', 'NSHEA ?', 'NSAPY ?', 'SD?', 'BTTX ?', 'SYCIM ?', 'SSSUD ?', 'SSLOC ?', 'SSSIM ?', 'SSAST ?',
    'OPSTS ?', 'OPCLA ?', 'OPTXM ?', 'PSINF1 ?', 'SSAUDSTS ?', 'SSEACSTS ?', 'SSLRSSTS ?', 'SSSDPSTS ?',
    'SSINFAISSTS ?', 'SSINFAISSIG ?', 'SSINFSIGGMS ?', 'SSKPI ?', 'SSPAAMOD ?', 'SSSDESTP ?', 'SSINFINA ?',
    'SSINS ?', 'SSECOSTS ?', 'SSFRSD ?', 'SYHDDEDI ?', 'PSRSZ ?', 'PSDIM ?', 'PSCEN ?', 'PSCLV ?', 'PSSURLEV ?',
    'SYHDD ?', 'SYHDMIDIAG ?', 'SYIPT ?', 'SYDT ?', 'PCDLS ?', 'VSASP ?', 'VSSC ?', 'VSVST ?', 'PV?',
    'PVCN ?', 'PVBR ?', 'PVDNR ?', 'DC?', 'PSLFE ?', 'PSLFL ?', 'PSCEI ?', 'PSPAN ?', 'Z2CV?', 'TFAN?', 'TPAN?', 'TMAN?', 'NSET ?', 'SSTO ?',
    'SSINFSIG ?', 'SYSDV ?', 'SYSMI ?', 'SSINFMO ?', 'VSMONI ?', 'VSAUDIO ?', 'PSSP: ?', 'PSFRONT?', 'PSDEH ?',
    'PSDELAY ?', 'PSGEQ ?', 'PSHEQ ?', 'PSRSTR ?', 'PSLFC ?', 'PSCNTAMT ?', 'PSCES ?', 'PSSPV ?', 'PSNEURAL ?',
    'PSDIC ?', 'PSIMAX ?', 'PSIMAXAUD ?', 'PSIMAXHPF ?', 'PSIMAXLPF ?', 'PSIMAXSWO ?', 'PSEFF ?', 'PSDEL ?',
    'PSAUROPR ?', 'PSAUROST ?', 'PSAUROMODE ?', 'SSSPC ?', 'SSLEV ?', 'SSSDE ?', 'SSCFR ?', 'SSTTR ?',
    'Z2PSBAS ?', 'Z2PSTRE ?', 'Z2CS?', 'Z2HPF?', 'Z2HDA?', 'Z2STBY?', 'PW?', 'MU?', 'Z2MU?', 'SLP?', 'Z2SLP?',
    'PSTONE CTRL ?', 'PSBAS ?', 'PSTRE ?', 'PSSWL ?', 'PSSWR ?', 'SSINFAISFSV ?', 'SSINFAISFOR ?',
    'SSINFSIGRES ?', 'SSFUN ?', 'SSSOD ?', 'SSHDM ?', 'SSDIN ?', 'SSANA ?', 'SSSLV ?', 'MSQUICK ?', 'SSINFFRM ?',
    'PSDYNEQ ?', 'PSDYNVOL ?', 'PSMULTEQ: ?', 'PSREFLEV ?', 'PSCINEMA EQ. ?', 'PSLOM ?', 'PSDRC ?', 'ECO?',
    'DIM ?', 'STBY?', 'MNMEN?', 'Z2QUICK ?', 'OPSMLALL ?', 'SSSMG ?', 'SSINFMO1INT ?', 'SSINFMO1HDR ?',
    'SSINFMO1RES ?', 'SSINFMO1FEA ?', 'SSINFMO1MFR ?', 'SSINFMO2INT ?', 'SSINFMO2HDR ?', 'SSINFMO2RES ?',
    'SSINFMO2FEA ?', 'SSINFMO2MFR ?', 'SSINFSIGHDR ?', 'SSINFSIGCOS ?', 'SSINFSIGPIX ?', 'SSINFSIGECI ?',
    'SSINFSIGFRL ?', 'NSFRN ?', 'Z2NAME ?', 'Z3NAME ?', 'Z3MU?', 'Z3CV?', 'Z3SLP?', 'Z3PSBAS ?', 'Z3PSTRE ?',
    'OPINFINS ?', 'OPINFASP ?', 'SYSDA ?', 'SSINFAISOFF ?', 'PVST ?', 'PVENH ?', 'SS4SF ?', 'SSSWM ?', 'SSCNV ?',
    'PSIMAXSWM ?', 'PCPAA ?', 'PCSPC ?', 'PCSCO ?', 'PCPAAHSP ?', 'PCPAALAY ?', 'PCSWO ?', 'PCBEL ?', 'PCLFL ?',
    'PCLDS ?', 'PCFRS ?', 'SSAEQALL ?', 'SSAEQEAC ?', 'SYHDDMAX ?', 'SYHDDHCP ?', 'SYHDDHDR ?', 'SYHDDDCR ?',
    'SYHDDDVN ?', 'SYHDDDTS ?', 'SYHDDDAT ?', 'SYHDDPCM ?', 'SYIPTRES ?'
)
# Levels, crossovers and distances of both speaker presets, without a Dirac
# filter and with each of the three. An unused filter place answers too, with
# old values: only PCDLS tells which are in use.
foreach ($family in 'PCLEV', 'PCCFR', 'PCSDE') {
    foreach ($preset in 'SP1', 'SP2') {
        foreach ($filter in '', 'SL1', 'SL2', 'SL3') { $TelnetQueries += "$family$preset$filter ?" }
    }
}
# The functions of Denon Control a model may lack, and the queries that tell
# them; where models spell one differently, either answer counts.
$AppFunctions = [ordered]@{
    'Zone 2'                      = @('Z2?')
    'Sleep timer'                 = @('SLP?')
    'Quick select'                = @('MSQUICK ?')
    'Sound mode menu'             = @('OPSMLALL ?')
    'Dirac Live'                  = @('PSDIRAC ?')
    'Dirac filter per source'     = @('PCDIRAC ?')
    'Dirac filters of all presets' = @('PCDLS ?')
    'Audyssey MultEQ'             = @('PSMULTEQ: ?')
    'Audyssey Dynamic EQ'         = @('PSDYNEQ ?')
    'Audyssey Dynamic Volume'     = @('PSDYNVOL ?')
    'Audyssey LFC'                = @('PSLFC ?')
    'Tone control'                = @('PSTONE CTRL ?')
    'Subwoofer levels'            = @('PSSWL ?')
    'LFE level'                   = @('PSLFE ?')
    'Dialogue Enhancer'           = @('PSDEH ?')
    'Audio delay'                 = @('PSDELAY ?')
    'Bass Sync'                   = @('PSBSC ?')
    'Restorer'                    = @('PSRSTR ?')
    'Graphic EQ'                  = @('PSGEQ ?')
    'Graphic EQ curves'           = @('SSAEQEAC ?', 'SSAEQLRS ?')
    'Headphone EQ'                = @('PSHEQ ?')
    'Dynamic compression'         = @('PSDRC ?')
    'Loudness management'         = @('PSLOM ?')
    'Cinema EQ'                   = @('PSCINEMA EQ. ?')
    'Speaker Virtualizer'         = @('PSSPV ?')
    'Center Spread'               = @('PSCES ?')
    'Neural:X'                    = @('PSNEURAL ?')
    'Dialog Control'              = @('PSDIC ?')
    'IMAX settings'               = @('PSIMAX ?')
    'Auro-Matic settings'         = @('PSAUROPR ?')
    'Auto Lip Sync'               = @('OPALS ?', 'SSALS ?')
    'Speaker presets'             = @('SPPR ?')
    'Speaker levels'              = @('SSLEV ?')
    'Speaker distances'           = @('SSSDE ?')
    'Crossovers'                  = @('SSCFR ?')
    'Tactile transducer'          = @('SSTTR ?')
    'Source names'                = @('SSFUN ?')
    'Input connectors'            = @('SSHDM ?')
    'Analogue video connectors'   = @('SSVDO ?')
    'Video Select'                = @('SV?')
    'Upscaler'                    = @('VSSCH ?')
    'HDMI output'                 = @('VSMONI ?')
    'HDMI signal'                 = @('SSINFSIGCOS ?')
    'What the TV supports'        = @('SSINFMO1RES ?', 'SSINFMO1HDR ?')
    'HDCP per input'              = @('SSHDC ?')
    '4K format of all inputs'     = @('SS4SF ?')
    '4K/8K format per input'      = @('SS48K ?')
    'Highest resolution per input' = @('SYHDDMAX ?')
    'HDMI limits per input'       = @('SYHDDEDI ?', 'SYHDDHCP ?', 'SYHDDHDR ?', 'SYHDDDCR ?', 'SYHDDDVN ?', 'SYHDDDTS ?', 'SYHDDDAT ?',
        'SYHDDPCM ?')
    'HDMI control'                = @('SSHOS ?')
    'On-screen display'           = @('SSOSD ?')
    'On-screen setup menu'        = @('MNMEN?')
    'Menu language'               = @('SSLAN ?')
    'Volume settings'             = @('SSVCTZMA ?')
    'Volume settings of zone 2'   = @('SSVCTZ2S ?')
    'Tone of zone 2'              = @('Z2PSBAS ?')
    'All Zone Stereo'             = @('MNZST?')
    'Bluetooth transmitter'       = @('BTTX ?')
    'Bluetooth headphones'        = @('OPTXM ?')
    'Trigger output'              = @('TR?')
    'Trigger output assignment'   = @('SSTO1 ?')
    'Display brightness'          = @('DIM ?')
    'Auto standby'                = @('STBY?')
    'ECO mode'                    = @('ECO?')
}
# Where a line of the same family can tell something else: the power of the
# Bluetooth transmitter, or another trigger output.
$AnswerPatterns = @{ 'OPTXM ?' = '^OPTXM (?!ACT$|END$)'; 'TR?' = '^TR1 ' }
# Quick select contents, memory, reset, reboot and the locks: some of these
# act on an older model even as a query, so none of them is ever sent.
$ForbiddenPrefixes = @('SSQS', 'MEMORY', 'CVZRL', 'formi', 'NSRBT', 'SYRST', 'RCKSK', 'SYPANEL', 'SYREMOTE', 'SYMNLOCK')
$StateQueries = @('PW?', 'ZM?', 'SI?', 'MV?', 'MU?', 'Z2?', 'Z3?')

# Each a single command per request: the receiver refuses more than five.
$AppCommands = @('GetAllZonePowerStatus', 'GetAllZoneVolume', 'GetAllZoneStereo', 'GetZoneName', 'GetRenameSource')
# The parameters the vendor app asks for; the locks are left out.
$AppCommands0300 = [ordered]@{
    GetDialogEnhancer    = @('mode')
    GetAudioDelay        = @('audiodelay')
    GetRestorerMode      = @('mode')
    GetBassSync          = @('basssync')
    GetEQSetting         = @('eqenable')
    GetAudyssey          = @('audysseylfc', 'containamount')
    GetSurroundParameter = @('dyncomp', 'loudness', 'cinemaeq', 'dtsneux', 'dialogcontrol', 'imax', 'imaxaud', 'imaxhpf', 'imaxlpf',
        'imaxswo', 'effectlev', 'delaytime', 'auro3dpre', 'auro3dstr')
    GetOptionBTTX        = @('output', 'connect')
    GetAirPlay           = @('airplay')
    GetSpotify           = @('spotify')
}
$HttpPages = @(
    '/goform/Deviceinfo.xml',
    '/goform/formMainZone_MainZoneXmlStatusLite.xml',
    '/goform/formZone2_Zone2XmlStatusLite.xml',
    '/goform/formZone3_Zone3XmlStatusLite.xml'
)
$UpnpPath = '/upnp/desc/aios_device/aios_device.xml'
$DiracPath = '/api/list-slots'
# Whether headphones are connected or only looked for; Telnet does not tell them apart.
$BluetoothPath = '/ACT/control'
$BluetoothAction = '"urn:schemas-denon-com:service:ACT:1#GetBluetoothStatus"'
$BluetoothBody = '<?xml version="1.0"?><s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/" s:encodingStyle="http://schemas.xmlsoap.org/soap/encoding/"><s:Body><u:GetBluetoothStatus xmlns:u="urn:schemas-denon-com:service:ACT:1"/></s:Body></s:Envelope>'
# The rest of that answer names the headphones and their addresses.
$BluetoothStates = @('connectedStatus', 'connectionType', 'hasPairedDevices')
# The path the app detects Web Control with; both generations answer it.
$WebControlProbe = '/ajax/globals/get_config?type=4'

# The newer Web Control: the pages an AVC-X3800H answered, without the
# diagnostics, firmware, usage data, lock, quick select, save/load and the
# "All settings" print pages.
# The inputs come first: a stopped scan has then learnt the given source names
# before other pages repeat them.
$NewWebControlPages = [ordered]@{
    inputs   = @(1, 2, 3, 4, 5, 6)
    audio    = @(1, 3, 4, 5, 7, 9, 10, 11, 14)
    control  = @(1, 2, 4, 5, 7, 8, 9, 10)
    general  = @(1, 2, 3, 4, 6, 8, 10, 12, 17, 19, 23)
    globals  = @(2, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13)
    info     = @(1, 2, 3)
    network  = @(1, 2, 4, 5, 6, 9, 10, 11, 12, 13)
    option   = @(1, 2, 4, 7, 8, 9, 10, 11, 12)
    speakers = @(1, 4, 5, 6, 7, 8, 10, 11, 12, 13, 15, 16, 17, 18, 24)
    video    = @(1, 3, 4, 7, 9, 11, 12, 13, 14)
}
# The older Web Control hangs on a page type it does not know, so only the
# areas' own menus decide; these entries are never read, offered or not.
$OldWebControlAreas = @('inputs', 'audio', 'video', 'speakers', 'network', 'general')
$OldSkippedEntries = @('QuickSelectNames', 'QuickSelectOptions', 'Firmware', 'UsageData', 'SetupLock', 'SaveLoad',
    'Reset', 'Diagnostics', 'RemoteID', 'CrestronConnected')
# Measured on an AVR-X3600H; globals has no menu page of its own.
$OldGlobalsPages = @(2, 3, 4, 5, 6, 7)
$MenuPage = 1
$OfferedValues = @('2', '3')
# The receiver's own spellings of entries whose names differ from the menu.
$NameRewrites = [ordered]@{ 'FOUR' = '4'; 'EIGHT' = '8'; 'TWO' = '2'; 'SURROUNDPARAMETER' = 'SURRONDPARAMETER' }

# HEOS: no account, no update check, no browsing (favourites and playlists
# are personal), no playing media.
$HeosPlayerCommands = @('get_player_info', 'get_play_state', 'get_volume', 'get_mute', 'get_play_mode')

# -- what the project knows ---------------------------------------------------------

# Everything else a receiver tells is listed apart, so a new function shows.
# Names from an AVC-X3800H and an AVR-X3600H: the functions and commands
# (without Get and Set) of their device info, and the offered setup menu entries.
$KnownFunctions = @(
    'AUX1', 'AUX2', 'Adjust', 'AirPlay', 'AllZoneMute', 'AllZonePower', 'AllZoneStereo', 'AllowUpdate', 'AspectRatio',
    'AudioDelay', 'Audyssey', 'AudysseyLfc', 'Auro3DMode', 'AuroMatic3DPreset', 'AuroMatic3DStrength', 'AutoLipSync',
    'AutoSetupMenuOff', 'AutoUpdate', 'BTTX', 'Bass', 'BassSync', 'BatteryMode', 'Blu-ray', 'Bluetooth', 'CBL/SAT',
    'CD', 'CenterSpread', 'ChannelLevel', 'CinemaEq', 'Clock', 'ClockAdjust', 'Connection', 'ContainmentAmount',
    'Cursor', 'DTSNeuralX', 'DVD', 'DelayTime', 'DeviceColor', 'DialogControl', 'DialogEnhancer', 'DialogLevel',
    'DiracLive', 'DynamicCompression', 'DynamicEq', 'DynamicVolume', 'ECO', 'EQAdjustDB', 'EQBand', 'EffectLevel',
    'ExternalContol', 'FirmwareUpdate', 'FrontDisplay', 'GAME', 'GAME1', 'GraphicEQ', 'HDMIUpscaler', 'HEOSapp',
    'HdmiAudioOut', 'HdmiSetup', 'HdmiVideoOut', 'HideSources', 'HighPassFilter', 'IMAX', 'IMAXAudioSettings',
    'InputMode', 'InputSelect', 'IpScaler', 'LFE', 'LchLevel', 'Lock', 'Loudness', 'LowPassFilter', 'Media Player',
    'MenuLock', 'MultEq', 'NETWORK', 'NetLink', 'NetworkInfo', 'OutputMode', 'OutputSettings', 'PHONO', 'PartyMode',
    'PictureMode', 'ProgressiveMode', 'Quick Select1', 'Quick Select2', 'Quick Select3', 'Quick Select4',
    'QuickSelectName', 'RchLevel', 'RefLevOffset', 'ResolutionAnalog', 'ResolutionHdmi', 'Restorer', 'RoomSize',
    'SOURCE', 'SetupLock', 'Sharpness', 'SleepTimer', 'SoundMode', 'SourceRename', 'SpeakerAB', 'SpeakerPreset',
    'SpeakerSelect', 'SpeakerSelection', 'SpeakerSelectionAll', 'SpeakerSelectionEach', 'SpeakerSelectionLR',
    'SpeakerVirtualizer', 'Spotify', 'StatusInfo', 'Subwoofer', 'SubwooferLevel', 'SubwooferMode', 'SubwooferOutput',
    'SurroundLevelCompensation', 'SurroundParameter', 'SystemFavorites', 'TUNER', 'TV AUDIO', 'ToneControl',
    'Transmitter', 'Treble', 'Update', 'UserManualViewer', 'VideoMode', 'VideoSelect', 'WakeupTimer', 'Zone2Setup',
    'ZoneRename', 'iPod/USB'
)
$KnownCommands = @(
    'ActiveSpeaker', 'AirPlay', 'AllZoneStereo', 'AllZoneVolume', 'AudioDelay', 'AudioInfo', 'Audyssey',
    'AudysseyEQCurveType', 'AudyssyInfo', 'AutoPreset', 'AutoRename', 'AutoStandby', 'BTTX', 'BassSync', 'BassTreble',
    'ChLevel', 'CheckUpdate', 'DefSourceRename', 'DeleteSource', 'DialogEnhancer', 'DialogLevel', 'Dimmer',
    'DiracLive', 'DiracLiveInfo', 'DynCompList', 'ECO', 'ECODisplay', 'ECOMeter', 'ECOMode', 'ECOPwOnDefault',
    'EQAdjustChList', 'EQOtherFunc', 'EQParameter', 'EQSetting', 'ExternalContol', 'Firmware', 'HEOSapp', 'HdmiSetup',
    'HideSources', 'IMAXList', 'InputSelect', 'InputSignal', 'IpScalerList', 'LRchLevel', 'MaxVolume', 'MenuLock',
    'NetworkInfo', 'OptionBTTX', 'OutputSettings', 'PictureMode', 'PresetList', 'PresetListPOST', 'PresetMemory',
    'PresetName', 'PresetNameDefault', 'PresetSkip', 'QuickSelect', 'QuickSelectMemory', 'QuickSelectName',
    'QuickSelectNameDefault', 'RenameSource', 'RestorerMode', 'SetupLock', 'SoundMode', 'SoundModeList',
    'SourceRename', 'SourceRenameDefault', 'SpeakerPreset', 'Spotify', 'Status', 'SubwooferLevel',
    'SurroundParameter', 'ToneControl', 'TunerTuneMode', 'Update', 'UpdateInfo', 'VideoInfo', 'VideoSelect',
    'ZoneName', 'ZoneNameDefault'
)
$KnownMenuEntries = @(
    'AirPlay', 'AllZoneSelect', 'AmpAssign', 'AudioDelay', 'Audyssey', 'Bass', 'BassSync', 'CenterLevelAdjust',
    'CrestronConnected', 'Crossovers', 'Diagnostics', 'DiracLive', 'DiracLiveSetup', 'Distances', 'ECO', 'Firmware',
    'FourKEightKSignalFormatPerInput', 'FourKSignalFormat', 'FrontDisplay', 'FrontSpeaker', 'GraphicEQ', 'HDCPSetup',
    'HDMISetup', 'HideSource', 'Information', 'InputAssign', 'LFEDistribution', 'LPFforLFE', 'Language', 'Levels',
    'NetworkControl', 'OnScreenDisplay', 'OutputSettings', 'OwnerManual', 'PictureAdjust', 'QobuzConnect',
    'QuickSelectNames', 'QuickSelectOptions', 'Restorer', 'RoonReady', 'SaveLoad', 'ScreenSaver', 'Settings',
    'SetupLock', 'SourceLevel', 'SourceRename', 'SpeakerConfig', 'SpeakerLayout', 'SpeakerPreset', 'SpotifyConnect',
    'SubwooferLevelAdjust', 'SubwooferOutput', 'SurroundParameter', 'TVFormat', 'TactileTransducer', 'TidalConnect',
    'TriggerOut1', 'UsageData', 'VideoSelect', 'Volume', 'ZONE2Setup', 'ZONERename'
)
# The receiver's name, and entries offered only now and then, such as with the
# Bluetooth transmitter on.
$KnownMenuEntries += @('FriendlyName', 'BluetoothTransmitter', 'ChannelLevelAdjust', 'DialogEnhancer', 'Subwoofer', 'Tone')
# Telnet lines that come without a query of their own: mirrored and channel
# levels, zone names, quick select contents, locks, serial numbers.
$KnownLines = @('SSTTL', 'CV', 'OPSML', 'R1', 'R2', 'R3', 'SSQS', 'SYMNLOCK', 'SYPANEL', 'SYREMOTE', 'SSINFCON', 'VIALL', 'NSE',
    'PCLEV', 'PCCFR', 'PCSDE', 'OPZST', 'SSDYNEQ', 'SSDYNVOL')

# -- timing ----------------------------------------------------------------------

# An AVC-X3800H pauses up to 0.52 s inside its speaker preset lists; a shorter
# wait files the rest of a list under the next query.
$TelnetQuietMs = 700
$TelnetSilentMs = 1500
$TelnetGapMs = 100
# A receiver that keeps talking still ends each read; the stop check follows it.
$TelnetMaxMs = 5000
$TelnetMaxLines = 2000
$TelnetMaxBytes = 1MB
$TelnetMaxLineLength = 4096
# HEOS may answer "command under process" first; more than this is no answer.
$HeosMaxProgress = 10
$HeosMaxLineBytes = 1MB
$HttpMaxBytes = 16MB
$HttpTimeoutSeconds = 10
$WebControlTimeoutSeconds = 30
$HeosTimeoutMs = 10000
$ConnectTimeoutMs = 5000

$ExistingFileMessage = '{0} exists already; choose another file name.'
# Goes into the shared file, so it names no path: that may hold the account name.
$FileErrorMessage = 'The scan could not write its file: the folder may be missing or read-only, or another program has the file open.'

# -- read-only guard --------------------------------------------------------------

function Assert-ReadOnlyQuery([string]$Query) {
    if (-not $Query.EndsWith('?')) { throw "Refused to send '$Query': not a query." }
    foreach ($prefix in $ForbiddenPrefixes) {
        if ($Query.StartsWith($prefix)) { throw "Refused to send '$Query'." }
    }
}

# -- receiver state ------------------------------------------------------------------

# The lines that change when someone operates the receiver; $null for others.
function Get-WatchKey([string]$Line) {
    if ($Line -match '^(PW|ZM|SI|MU)') { return $Matches[1] }
    if ($Line -match '^MV\d') { return 'MV' }
    if ($Line -match '^(Z[23])(ON|OFF)$') { return $Matches[1] }
    return $null
}

# Throws when a watched line differs from what the receiver said before;
# a watched kind first seen now becomes part of the baseline.
function Assert-Unchanged([string]$Line, [hashtable]$Baseline) {
    $key = Get-WatchKey $Line
    if (-not $key) { return }
    if (-not $Baseline.ContainsKey($key)) { $Baseline[$key] = $Line; return }
    if ($Baseline[$key] -ne $Line) { throw [System.OperationCanceledException]::new("receiver changed: $Line") }
}

# -- Telnet ------------------------------------------------------------------------

function New-TcpConnection([string]$Target, [int]$Port) {
    $client = New-Object System.Net.Sockets.TcpClient
    $pending = $client.BeginConnect($Target, $Port, $null, $null)
    if (-not $pending.AsyncWaitHandle.WaitOne($ConnectTimeoutMs)) {
        $client.Close()
        throw "No answer on port $Port."
    }
    $client.EndConnect($pending)
    return $client
}

function Open-Telnet([string]$Target) {
    $client = New-TcpConnection $Target $TelnetPort
    return @{ Client = $client; Stream = $client.GetStream(); Pending = ''; Started = [Diagnostics.Stopwatch]::StartNew() }
}

# Lines until $QuietMs pass after the last one, or $SilentMs without any.
# The ceilings come before every line and every read: a receiver that never
# pauses would otherwise keep this loop reading for good.
function Read-TelnetLines($Telnet, [int]$QuietMs, [int]$SilentMs) {
    $lines = New-Object System.Collections.Generic.List[string]
    $buffer = New-Object byte[] $TelnetMaxLineLength
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $lastLine = $null
    $received = 0
    while ($true) {
        $tooMuch = $clock.ElapsedMilliseconds -ge $TelnetMaxMs -or $lines.Count -ge $TelnetMaxLines -or $received -ge $TelnetMaxBytes
        # Lines still pending belong to this cut reply; kept, the next query would show them.
        if ($tooMuch) { $Telnet.Pending = ''; return , $lines.ToArray() }
        $end = $Telnet.Pending.IndexOfAny([char[]]"`r`n")
        # Text without a line end becomes a line of its own at the length limit.
        if ($end -lt 0 -and $Telnet.Pending.Length -ge $TelnetMaxLineLength) { $end = $Telnet.Pending.Length }
        if ($end -ge 0) {
            $line = $Telnet.Pending.Substring(0, $end).TrimEnd()
            $Telnet.Pending = $Telnet.Pending.Substring([math]::Min($end + 1, $Telnet.Pending.Length))
            if ($line.Trim()) { $lines.Add($line); $lastLine = $clock.ElapsedMilliseconds }
            continue
        }
        if ($Telnet.Client.Available -gt 0) {
            # Never more than fits under the length limit, so the text kept stays bounded.
            $count = $Telnet.Stream.Read($buffer, 0, $TelnetMaxLineLength - $Telnet.Pending.Length)
            $received += $count
            $Telnet.Pending += [Text.Encoding]::UTF8.GetString($buffer, 0, $count)
            continue
        }
        $quietEnough = $null -ne $lastLine -and ($clock.ElapsedMilliseconds - $lastLine) -ge $QuietMs
        $silentEnough = $null -eq $lastLine -and $clock.ElapsedMilliseconds -ge $SilentMs
        if ($quietEnough -or $silentEnough) { return , $lines.ToArray() }
        Start-Sleep -Milliseconds 20
    }
}

function Send-TelnetQuery($Telnet, [string]$Query) {
    Assert-ReadOnlyQuery $Query
    $bytes = [Text.Encoding]::ASCII.GetBytes("$Query`r")
    $Telnet.Stream.Write($bytes, 0, $bytes.Length)
    $lines = Read-TelnetLines $Telnet $TelnetQuietMs $TelnetSilentMs
    Start-Sleep -Milliseconds $TelnetGapMs
    return , $lines
}

# -- HTTP --------------------------------------------------------------------------

function New-HttpClient([int]$TimeoutSeconds) {
    $handler = New-Object System.Net.Http.HttpClientHandler
    # The receiver is on the local network; a system proxy cannot reach it.
    $handler.UseProxy = $false
    # The older Web Control has a self-signed certificate.
    $handler.ServerCertificateCustomValidationCallback = [System.Net.Http.HttpClientHandler]::DangerousAcceptAnyServerCertificateValidator
    $client = New-Object System.Net.Http.HttpClient $handler
    $client.Timeout = [TimeSpan]::FromSeconds($TimeoutSeconds)
    $client.MaxResponseContentBufferSize = $HttpMaxBytes
    # The receiver does not answer "100 Continue"; waiting for it only delays.
    $client.DefaultRequestHeaders.ExpectContinue = $false
    return $client
}

# IPv6 needs brackets in a URL and its zone id escaped.
function Get-UrlHost([string]$Target) {
    if ($Target.Contains(':')) { return '[' + $Target.Replace('%', '%25') + ']' }
    return $Target
}

# No body means GET; a [string] parameter would turn $null into "" and POST.
function Invoke-Http($Client, [string]$Url, $Body = $null, [string]$SoapAction = '') {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    try {
        if ($null -eq $Body) {
            $response = $Client.GetAsync($Url).GetAwaiter().GetResult()
        } else {
            $content = New-Object System.Net.Http.StringContent $Body, ([Text.Encoding]::UTF8), 'text/xml'
            if ($SoapAction) { $content.Headers.Add('SOAPACTION', $SoapAction) }
            $response = $Client.PostAsync($Url, $content).GetAwaiter().GetResult()
        }
        # Bytes as UTF-8: a body without a charset is no Latin-1 text.
        $bytes = $response.Content.ReadAsByteArrayAsync().GetAwaiter().GetResult()
        return [ordered]@{ status = [int]$response.StatusCode; seconds = [math]::Round($clock.Elapsed.TotalSeconds, 2); answer = [Text.Encoding]::UTF8.GetString($bytes) }
    } catch {
        return [ordered]@{ status = 'no answer'; seconds = [math]::Round($clock.Elapsed.TotalSeconds, 2); answer = $_.Exception.GetBaseException().Message }
    }
}

function Get-AppCommandBody([string]$Command) {
    return "<?xml version=`"1.0`" encoding=`"utf-8`"?>`n<tx>`n<cmd id=`"1`">$Command</cmd>`n</tx>`n"
}

function Get-AppCommand0300Body([string]$Command, [string[]]$Parameters) {
    $list = ($Parameters | ForEach-Object { "<param name=`"$_`"/>`n" }) -join ''
    return "<?xml version=`"1.0`" encoding=`"utf-8`"?>`n<tx>`n<cmd id=`"3`">`n<name>$Command</name>`n<list>`n$list</list>`n</cmd>`n</tx>`n"
}

# The state fields of an answer whose status is a document of its own, escaped
# inside it; '' for any other answer.
function Get-BluetoothState([string]$Answer) {
    $status = [Net.WebUtility]::HtmlDecode($Answer)
    $told = foreach ($name in $BluetoothStates) {
        $match = [regex]::Match($status, "<$name>(\w+)</$name>")
        if ($match.Success) { "$name=$($match.Groups[1].Value)" }
    }
    return @($told) -join ' '
}

# -- which functions the receiver has ----------------------------------------------

# Whether a reply tells the value asked for: other lines can arrive at the same
# time, and the end line of an empty list tells nothing.
function Test-Answered([string]$Query, [string[]]$Lines) {
    if ($AnswerPatterns.ContainsKey($Query)) { return @($Lines | Where-Object { $_ -cmatch $AnswerPatterns[$Query] }).Count -gt 0 }
    $name = $Query.TrimEnd('?').TrimEnd()
    return @($Lines | Where-Object { $_ -and $_.StartsWith($name, [StringComparison]::Ordinal) -and $_.Substring($name.Length).Trim() -ne 'END' }).Count -gt 0
}

function Get-AppFunctions($Entries) {
    $requests = @($Entries | Where-Object { $_.part -in 'telnet', 'state' } | ForEach-Object { $_.request -replace '^(before|after) ', '' })
    # From all of them: a value can come under the next query or with a page.
    $lines = @($Entries | ForEach-Object { $_['lines'] } | Where-Object { $_ })
    $found = [ordered]@{}
    foreach ($function in $AppFunctions.Keys) {
        $asked = @($AppFunctions[$function] | Where-Object { $requests -contains $_ })
        $answered = @($asked | Where-Object { Test-Answered $_ $lines })
        $found[$function] = if ($answered.Count) { 'yes' } elseif ($asked.Count) { 'no answer' } else { 'not asked' }
    }
    return $found
}

# -- what the project does not know yet ---------------------------------------------

# The names only, with where they turned up; the values are in the entries. A new
# line that starts like a known short one (MS, SI, TR) is not noticed.
function Get-Unknown($Entries) {
    $known = @($TelnetQueries + $StateQueries | ForEach-Object { $_.TrimEnd('?').TrimEnd() }) + $KnownLines
    $knownPattern = '^(?:' + (@($known | ForEach-Object { [regex]::Escape($_) }) -join '|') + ')'
    $telnet = [ordered]@{}
    $functions = @()
    $commands = @()
    $menuEntries = @()
    foreach ($entry in $Entries) {
        foreach ($line in @($entry['lines'])) {
            $name = [regex]::Match([string]$line, '^[A-Z][A-Z0-9]+').Value
            $isKnown = -not $name -or $line -cmatch $knownPattern
            if (-not $isKnown -and -not $telnet.Contains($name)) { $telnet[$name] = "$name ($($entry.part) $($entry.request))" }
        }
        $answer = [string]$entry['answer']
        if ($entry.request -eq $HttpPages[0]) {
            $functions += @(Get-ElementTexts $answer @('FuncName') | Where-Object { $KnownFunctions -notcontains $_ })
            $names = @([regex]::Matches($answer, '<((?:Get|Set)[A-Z]\w*)') | ForEach-Object { $_.Groups[1].Value })
            $commands += @($names | Where-Object { $KnownCommands -notcontains $_.Substring(3) })
        }
        # Of a menu page, the entries it offers (2 = greyed, 3 = shown).
        if ($entry.request -eq "$MenuPage" -and $answer -match '<(listSetupMenu|ListOptionMenu)\b') {
            foreach ($match in [regex]::Matches($answer, '<(\w+)(?:\s[^>]*)?>([^<]*)</\1>')) {
                $isOffered = $OfferedValues -contains $match.Groups[2].Value.Trim()
                if ($isOffered -and $KnownMenuEntries -notcontains $match.Groups[1].Value) { $menuEntries += "$($entry.part)/$($match.Groups[1].Value)" }
            }
        }
    }
    return [ordered]@{
        telnet       = @($telnet.Values)
        functions    = @($functions | Sort-Object -Unique)
        commands     = @($commands | Sort-Object -Unique)
        menu_entries = @($menuEntries | Sort-Object -Unique)
    }
}

# -- the older Web Control's own menus ---------------------------------------------

# The area's own interface script, next to the page. Every area page also
# loads the shared one from its parent folder, whose numbers mean something
# else: a source with a slash is never taken.
function Get-AreaScriptName([string]$Html) {
    $match = [regex]::Match($Html, 'src="([^"/]+ServerInterface\.js)"')
    if ($match.Success) { return $match.Groups[1].Value }
    return $null
}

function Get-ConfigTable([string]$Script) {
    $table = [ordered]@{}
    foreach ($match in [regex]::Matches($Script, 'CONFIG_([A-Z0-9_]+):"(\d+)"')) {
        $name = $match.Groups[1].Value
        if ($name.StartsWith('OPTION_')) { continue }
        if (-not $table.Contains($name)) { $table[$name] = [int]$match.Groups[2].Value }
    }
    return $table
}

function ConvertTo-EntryKey([string]$Name) {
    $key = ($Name.ToUpperInvariant() -replace '[^A-Z0-9]', '')
    foreach ($word in $NameRewrites.Keys) { $key = $key.Replace($word, $NameRewrites[$word]) }
    return $key
}

# The page types of the entries the menu offers (2 = greyed, 3 = shown).
function Get-OfferedPages([string]$MenuXml, $ConfigTable) {
    $byKey = @{}
    foreach ($name in $ConfigTable.Keys) { $byKey[(ConvertTo-EntryKey $name)] = $ConfigTable[$name] }
    $result = [ordered]@{ read = @(); not_mapped = @(); left_out = @() }
    foreach ($match in [regex]::Matches($MenuXml, '<(\w+)(?:\s[^>]*)?>([^<]*)</\1>')) {
        $entry = $match.Groups[1].Value
        if ($OfferedValues -notcontains $match.Groups[2].Value.Trim()) { continue }
        if ($OldSkippedEntries -contains $entry) { $result.left_out += $entry; continue }
        $key = ConvertTo-EntryKey $entry
        if ($byKey.ContainsKey($key)) { $result.read += $byKey[$key] } else { $result.not_mapped += $entry }
    }
    return $result
}

# -- redaction -----------------------------------------------------------------------

# Elements whose text goes, nested elements' too; the case is the receiver's own.
$SensitiveElements = @('FriendlyName', 'friendlyName', 'CurrentName', 'SSID', 'MacAddress', 'Ethernet', 'WiFi',
    'Rename', 'Auto', 'Name', 'SourceName', 'ZoneName', 'Url', 'Path', 'serialNumber', 'UDN', 'DeviceID', 'lanMac',
    'wlanMac', 'IpAddress', 'Dirac')
# Answers that are names and nothing else: every text in them goes.
$NameOnlyAnswers = @('AppCommand GetZoneName', 'AppCommand GetRenameSource', 'globals 6')
# Telnet lines that carry a name after the command, the name in the second
# group. Dirac slot names come as PCDLSSL<n>NAMESP<n> and as OPDLSSL<n>NAME.
# The zones (R1 to R3), the quick selects and the block with the serial numbers
# are sent without a query, under any other one; the receiver's defaults stay.
$TelnetNameLines = @('^(NSFRN|Z2NAME|Z3NAME)\s*(\S.*)$', '^(PCDLSSL\S*NAME\S*)\s(.*)$', '^(OPDLSSL\d+NAME)\s*(\S.*)$',
    '^(R[123])(?!(?:MAIN ZONE|ZONE ?[23])$)\s*(\S.*)$', '^(SSQS\d+QSN)\s+(?!Quick Select ?\d$)(\S.*)$',
    '^(VIALL(?:PRODUCTID|RSTR|S/N|\w*MAC))\W*(\S.*)$')
# The network setup, the time zone and the source names, which are not shared: the receiver's own
# source names cannot be told from given ones in these lines.
$SensitiveTelnet = $TelnetNameLines + @('^(NSET\d(?!CON|DHC)[A-Z]+)\s*(\S.*)$', '^(SSTIZ)\s*(\S.*)$', '^(SSFUN\S+)\s(.*)$')
$HeosKeys = @('name', 'ip', 'serial', 'mac', 'ssid', 'service_username')
$HeosKeysAlways = @('ip', 'serial', 'mac', 'ssid', 'service_username')
$DiracKeys = @('name', 'description', 'path')
# Values found in these are replaced everywhere: the receiver's name shows up
# in HEOS, UPnP and Telnet alike.
$SharedElements = @('FriendlyName', 'friendlyName', 'serialNumber', 'UDN', 'SSID', 'DeviceID')
$ModelElements = @('ModelName', 'modelName', 'ManualModelName')
# Shorter values would take common words with them.
$MinSharedLength = 4
$SensitivePatterns = @(
    # Private IPv4 only: version numbers like 3.90.50.82 stay.
    '(?<![\d.])(?:10(?:\.\d{1,3}){3}|127(?:\.\d{1,3}){3}|192\.168(?:\.\d{1,3}){2}|169\.254(?:\.\d{1,3}){2}|172\.(?:1[6-9]|2\d|3[01])(?:\.\d{1,3}){2})(?!\.?\d)',
    '(?<![0-9A-Za-z])[0-9A-Fa-f]{2}(?:[:-][0-9A-Fa-f]{2}){5}(?![0-9A-Za-z])',
    # A MAC address without separators, as the network pages show it.
    '(?<![0-9A-Za-z])[0-9A-Fa-f]{12}(?![0-9A-Za-z])',
    '(?i)(?<![\w:])(?:[0-9a-f]{1,4}:){3,7}[0-9a-f]{1,4}(?![\w:])',
    '(?i)(?<![\w:])[0-9a-f]{1,4}(?::[0-9a-f]{1,4})*::(?:[0-9a-f]{1,4}(?::[0-9a-f]{1,4})*)?(?![\w:])',
    '[\w.+-]+@[\w-]+\.[\w.-]+',
    # Serial numbers: letters, then a long run of digits.
    '(?<![0-9A-Za-z])[A-Z]{2,6}\d{7,}(?![0-9A-Za-z])'
)

function Get-ElementTexts([string]$Text, [string[]]$Elements) {
    $found = @()
    foreach ($element in $Elements) {
        foreach ($match in [regex]::Matches($Text, "<$element(?:\s[^>]*)?>([^<]+)</$element>")) {
            $found += $match.Groups[1].Value.Trim()
        }
    }
    return $found
}

function Get-JsonValues([string]$Text, [string]$Key) {
    return @([regex]::Matches($Text, "`"$Key`"\s*:\s*`"((?:[^`"\\]|\\.)*)`"") | ForEach-Object { $_.Groups[1].Value })
}

# The app's rename list pairs each source's own name with the one shown,
# padded with spaces.
function Get-RenameCommandPairs([string]$Text) {
    foreach ($item in [regex]::Matches($Text, '(?s)<list>\s*<name>([^<]*)</name>\s*<rename>([^<]*)</rename>')) {
        [pscustomobject]@{ Name = $item.Groups[1].Value.Trim(); Rename = $item.Groups[2].Value.Trim() }
    }
}

# The receiver's own names for its sources, from any answer that states them.
function Get-DefaultSourceNames($Entries) {
    $names = @()
    foreach ($entry in $Entries) {
        $text = [string]$entry['answer']
        $names += Get-ElementTexts $text @('Default', 'DefaultName')
        $names += @(Get-RenameCommandPairs $text | ForEach-Object { $_.Name })
    }
    return @($names | Where-Object { $_ } | Sort-Object -Unique)
}

# Names given to a source or taken from the device connected to it (the
# Source entries of the source rename page, the app's rename list); a default
# name stays everywhere. Short ones count too: a source may well be called "PC".
function Get-SourceNames([string]$Text, [string[]]$DefaultNames) {
    $names = @()
    foreach ($source in [regex]::Matches($Text, '(?s)<Source\b[^>]*>(.*?)</Source>')) {
        $default = [regex]::Match($source.Groups[1].Value, '<Default>([^<]*)</Default>')
        if (-not $default.Success) { continue }
        foreach ($given in [regex]::Matches($source.Groups[1].Value, '<(?:Rename|Auto)>([^<]+)</(?:Rename|Auto)>')) {
            $name = $given.Groups[1].Value.Trim()
            if ($name -and $name -ne $default.Groups[1].Value.Trim()) { $names += $name }
        }
    }
    # The list spells its own names differently ("GAME1" shown as "Game"): a
    # default name stated elsewhere is not a given one.
    foreach ($pair in Get-RenameCommandPairs $Text) {
        $isDefault = $pair.Rename -eq $pair.Name -or $DefaultNames -contains $pair.Rename
        if ($pair.Rename -and -not $isDefault) { $names += $pair.Rename }
    }
    return $names
}

# Lists that show source names without their defaults next to them: a value
# stays only when it is a default name, so a given name goes even when the
# page that tells the given names failed.
function Protect-SourceLabels([string]$Text, [string[]]$DefaultNames) {
    if (-not $Text) { return $Text }
    $Text = [regex]::Replace($Text, '(?s)(<PassThroughSource\b.*?<List>)(.*?)(</List>)', {
            param($list)
            $items = [regex]::Replace($list.Groups[2].Value, '<(\w+)(\s[^>]*)?>([^<]*)</\1>', {
                    param($item)
                    $value = $item.Groups[3].Value.Trim()
                    if (-not $value -or $DefaultNames -contains $value) { return $item.Value }
                    $name = $item.Groups[1].Value
                    return "<$name$($item.Groups[2].Value)>$Redacted</$name>"
                })
            return $list.Groups[1].Value + $items + $list.Groups[3].Value
        })
    # A shortcut's shown name equals its function unless someone gave one.
    return [regex]::Replace($Text, '(?s)<Shortcut>.*?</Shortcut>', {
            param($shortcut)
            $function = ConvertTo-EntryKey ([regex]::Match($shortcut.Value, '<FuncName>([^<]*)</FuncName>').Groups[1].Value)
            return [regex]::Replace($shortcut.Value, '<DispName>([^<]*)</DispName>', {
                    param($shown)
                    $value = $shown.Groups[1].Value.Trim()
                    $isOwnName = (ConvertTo-EntryKey $value) -eq $function -or $DefaultNames -contains $value
                    if ($isOwnName) { return $shown.Value }
                    return "<DispName>$Redacted</DispName>"
                })
        })
}

# The values to replace in every answer, from all answers at once.
function Get-SharedValues($Entries, [string]$Target, [string[]]$DefaultNames) {
    $values = @()
    $models = @()
    foreach ($entry in $Entries) {
        $text = [string]$entry['answer']
        $values += Get-ElementTexts $text $SharedElements
        $models += Get-ElementTexts $text $ModelElements
        if ($entry.part -eq 'heos' -and $entry.request -like 'player/*') {
            $values += Get-JsonValues $text 'name'
            $values += Get-JsonValues $text 'serial'
            $models += Get-JsonValues $text 'model'
        }
        foreach ($line in @($entry['lines'])) {
            foreach ($pattern in $TelnetNameLines) {
                $name = [regex]::Match([string]$line, $pattern)
                if ($name.Success) { $values += $name.Groups[2].Value.Trim() }
            }
        }
    }
    if ($Target) { $values += $Target }
    $kept = @($values | Where-Object { $_ -and $_.Length -ge $MinSharedLength -and $models -notcontains $_ -and $_ -ne $Redacted })
    # A source called "0" would take every such number with it; a name
    # without a letter tells nothing about anyone.
    foreach ($entry in $Entries) { $kept += @(Get-SourceNames ([string]$entry['answer']) $DefaultNames | Where-Object { $_ -match '\p{L}' }) }
    if (-not $kept) { return @() }
    # Longest first, so that a name containing another goes whole.
    return @($kept | Sort-Object -Unique | Sort-Object Length -Descending)
}

# Hides the text inside each $Element and keeps the elements nested in it. An
# empty <Name/> has no end tag; taken for a start, it would reach to the next one.
function Protect-ElementText([string]$Text, [string]$Element) {
    return [regex]::Replace($Text, "(?s)<$Element(?:\s[^>]*)?(?<!/)>.*?</$Element>", {
            param($whole)
            return [regex]::Replace($whole.Value, '(?s)<!\[CDATA\[.*?\]\]>|<[^>]*>|[^<]+', {
                    param($part)
                    $isTag = $part.Value.StartsWith('<') -and -not $part.Value.StartsWith('<![CDATA[')
                    if ($isTag -or -not $part.Value.Trim()) { return $part.Value }
                    return $Redacted
                })
        })
}

function Protect-Text([string]$Text, [string]$Kind, [string[]]$SharedValues) {
    if (-not $Text) { return $Text }
    if ($Kind -eq 'names') {
        $Text = [regex]::Replace($Text, '>[^<]*[^<\s][^<]*<', ">$Redacted<")
    }
    if ($Kind -in 'xml', 'names') {
        foreach ($element in $SensitiveElements) { $Text = Protect-ElementText $Text $element }
    }
    if ($Kind -eq 'telnet') {
        foreach ($pattern in $SensitiveTelnet) { $Text = [regex]::Replace($Text, $pattern, "`$1 $Redacted") }
    }
    if ($Kind -in 'heos-player', 'heos', 'dirac') {
        $keys = @{ 'heos-player' = $HeosKeys; 'heos' = $HeosKeysAlways; 'dirac' = $DiracKeys }[$Kind]
        foreach ($key in $keys) {
            $Text = [regex]::Replace($Text, "(`"$key`"\s*:\s*)`"(?:[^`"\\]|\\.)*`"", "`$1`"$Redacted`"")
        }
    }
    $hideValues = {
        param([string]$Value)
        foreach ($shared in $SharedValues) {
            if (-not $shared) { continue }
            $Value = [regex]::Replace($Value, '(?<![\w])' + [regex]::Escape($shared) + '(?![\w])', $Redacted)
        }
        foreach ($pattern in $SensitivePatterns) { $Value = [regex]::Replace($Value, $pattern, $Redacted) }
        return $Value
    }
    return Edit-Values $Text $hideValues
}

# Runs $Edit over the values of an XML or JSON answer only: a name such as
# "Volume" must not rename the element <Volume>, nor "name" a JSON key, nor a
# MAC pattern take a long JSON number. Other text is edited whole.
function Edit-Values([string]$Text, [scriptblock]$Edit) {
    $start = $Text.TrimStart()
    if ($start.StartsWith('<')) {
        return [regex]::Replace($Text, '<[^>]*>|[^<]+', {
                param($part)
                if (-not $part.Value.StartsWith('<')) { return & $Edit $part.Value }
                return [regex]::Replace($part.Value, '(=\s*)("[^"]*"|''[^'']*'')', { param($attribute) $attribute.Groups[1].Value + (& $Edit $attribute.Groups[2].Value) })
            })
    }
    if ($start.StartsWith('{') -or $start.StartsWith('[')) {
        return [regex]::Replace($Text, '"(?:[^"\\]|\\.)*"(\s*:)?', {
                param($string)
                if ($string.Groups[1].Success) { return $string.Value }
                return & $Edit $string.Value
            })
    }
    return & $Edit $Text
}

function Get-AnswerKind($Entry) {
    if ($NameOnlyAnswers -contains "$($Entry.part) $($Entry.request)") { return 'names' }
    switch ($Entry.part) {
        'heos' { if ($Entry.request -like 'player/*' -or $Entry.request -like 'group/*') { return 'heos-player' } return 'heos' }
        'dirac' { return 'dirac' }
        'telnet' { return 'plain' }
    }
    return 'xml'
}

# A HEOS id where it stands as one: a pid or gid field of an answer, or the
# parameter of a request or message. The same number elsewhere is no id.
$HeosIdPattern = '(?<key>"(?<kind>pid|gid)"\s*:\s*)(?:"(?<id>-?\d+)"|(?<id>-?\d+))|(?<key>\b(?<kind>pid|gid)=)(?<id>-?\d+)'

# HEOS numbers each player and group for good; one file gets its own
# numbering, the same id the same placeholder throughout.
function Get-HeosIdMap($Entries) {
    $map = [ordered]@{}
    foreach ($entry in $Entries) {
        if ($entry.part -ne 'heos') { continue }
        foreach ($match in [regex]::Matches("$($entry.request) $($entry['answer'])", $HeosIdPattern)) {
            $id = $match.Groups['id'].Value
            if ($map.Contains($id)) { continue }
            $kind = if ($match.Groups['kind'].Value -eq 'pid') { 'player' } else { 'group' }
            $map[$id] = "$kind-$(@($map.Values | Where-Object { $_ -like "$kind-*" }).Count + 1)"
        }
    }
    return $map
}

function Protect-HeosIds([string]$Text, $IdMap) {
    if (-not $Text) { return $Text }
    return [regex]::Replace($Text, $HeosIdPattern, {
            param($match)
            $key = $match.Groups['key'].Value
            $placeholder = $IdMap[$match.Groups['id'].Value]
            # A number in a field became a word: quoted, so the answer stays valid JSON.
            if ($key.StartsWith('"')) { return "$key`"$placeholder`"" }
            return "$key$placeholder"
        })
}

# Every text of every entry passes here.
function Protect-Entries($Entries, [string]$Target) {
    $defaultNames = Get-DefaultSourceNames $Entries
    $shared = Get-SharedValues $Entries $Target $defaultNames
    $heosIds = Get-HeosIdMap $Entries
    $protected = @()
    foreach ($entry in $Entries) {
        $copy = [ordered]@{}
        foreach ($field in $entry.Keys) { $copy[$field] = $entry[$field] }
        if ($copy.Contains('request')) { $copy.request = Protect-Text ([string]$copy.request) 'plain' $shared }
        $kind = Get-AnswerKind $entry
        if ($copy.Contains('answer') -and $kind -eq 'xml') { $copy.answer = Protect-SourceLabels ([string]$copy.answer) $defaultNames }
        if ($copy.Contains('answer')) { $copy.answer = Protect-Text ([string]$copy.answer) $kind $shared }
        if ($entry.part -eq 'heos') {
            $copy.request = Protect-HeosIds $copy.request $heosIds
            if ($copy.Contains('answer')) { $copy.answer = Protect-HeosIds $copy.answer $heosIds }
        }
        if ($copy.Contains('lines')) {
            $copy.lines = @($copy.lines | ForEach-Object { Protect-Text ([string]$_) 'telnet' $shared })
        }
        $protected += $copy
    }
    return , $protected
}

# The texts of a note, however deeply nested; numbers and flags stay.
function Protect-Note($Note, [string[]]$SharedValues) {
    if ($Note -is [string]) { return Protect-Text $Note 'plain' $SharedValues }
    if ($Note -is [System.Collections.IDictionary]) {
        $copy = [ordered]@{}
        foreach ($key in $Note.Keys) { $copy[$key] = Protect-Note $Note[$key] $SharedValues }
        return $copy
    }
    if ($Note -is [System.Collections.IEnumerable]) { return , @($Note | ForEach-Object { Protect-Note $_ $SharedValues }) }
    return $Note
}

# One owner for redaction: everything written to the file passes here, the
# entries as well as the scan's own notes.
function Protect-Report($Report, [string]$Target) {
    $sharedValues = Get-SharedValues $Report.entries $Target (Get-DefaultSourceNames $Report.entries)
    $copy = [ordered]@{}
    foreach ($key in $Report.Keys) {
        if ($key -eq 'entries') { $copy.entries = Protect-Entries $Report.entries $Target; continue }
        $copy[$key] = Protect-Note $Report[$key] $sharedValues
    }
    return $copy
}

# -- JSON ----------------------------------------------------------------------------
# Of its own: ConvertTo-Json of Windows PowerShell cuts nesting at depth 2
# and writes < and > as escapes.

function ConvertTo-JsonText($Value) {
    if ($null -eq $Value) { return 'null' }
    if ($Value -is [bool]) { if ($Value) { return 'true' } return 'false' }
    if ($Value -is [int] -or $Value -is [long] -or $Value -is [double]) {
        return ([double]$Value).ToString('R', [Globalization.CultureInfo]::InvariantCulture)
    }
    if ($Value -is [string]) {
        $escaped = [regex]::Replace($Value, '[\\"\x00-\x1f]', {
                param($match)
                switch ($match.Value) {
                    '\' { return '\\' }
                    '"' { return '\"' }
                    "`n" { return '\n' }
                    "`r" { return '\r' }
                    "`t" { return '\t' }
                    default { return '\u{0:x4}' -f [int][char]$match.Value }
                }
            })
        return '"' + $escaped + '"'
    }
    if ($Value -is [System.Collections.IDictionary]) {
        $pairs = foreach ($key in $Value.Keys) { (ConvertTo-JsonText ([string]$key)) + ': ' + (ConvertTo-JsonText $Value[$key]) }
        return '{' + (@($pairs) -join ', ') + '}'
    }
    if ($Value -is [System.Collections.IEnumerable]) {
        $items = foreach ($item in $Value) { ConvertTo-JsonText $item }
        return '[' + (@($items) -join ', ') + ']'
    }
    return ConvertTo-JsonText ([string]$Value)
}

# -- the summary ---------------------------------------------------------------------

# What is unknown comes from the redacted answers: a line that lost its
# beginning may start with a name or a serial number.
function Get-Summary($Entries, [string]$Target) {
    return [ordered]@{ functions = Get-AppFunctions $Entries; unknown = Get-Unknown (Protect-Entries $Entries $Target) }
}

function Get-SummaryText($Report) {
    $states = $Report.functions
    $namesOf = { param($state) @($states.Keys | Where-Object { $states[$_] -eq $state }) }
    "$(@(& $namesOf 'yes').Count) of $($states.Count) functions of Denon Control are there."
    $silent = @(& $namesOf 'no answer')
    if ($silent.Count) { "No answer to: $($silent -join ', ')." }
    $notAsked = @(& $namesOf 'not asked')
    if ($notAsked.Count) { "$($notAsked.Count) functions were not asked for." }
    $new = @($Report.unknown.Values | ForEach-Object { $_ })
    if ($new.Count) { "New to the project, please share the file: $($new -join ', ')." }
}

# -- the report ----------------------------------------------------------------------

function New-Report {
    return [ordered]@{
        tool        = 'denon_scan'
        format      = 1
        started     = (Get-Date).ToString('s')
        finished    = $null
        stopped     = $null
        standby     = $false
        web_control = $null
        functions   = $null
        unknown     = $null
        entries     = New-Object System.Collections.Generic.List[object]
    }
}

# The first save claims the name: a move never replaces a file, so of two
# scans that chose the same name only one gets it. Later saves replace only
# what this scan wrote itself.
function Publish-Report([string]$Temporary, [string]$Full, $Output) {
    if ($null -eq $Output.Written) {
        try { [IO.File]::Move($Temporary, $Full); return }
        catch [IO.IOException] { if (-not [IO.File]::Exists($Full)) { throw } }
        $Output.Refused = $true
        throw ($ExistingFileMessage -f $Output.Path)
    }
    $isOwn = [IO.File]::Exists($Full) -and [IO.File]::ReadAllText($Full) -ceq $Output.Written
    if (-not $isOwn) {
        $Output.Refused = $true
        throw "$($Output.Path) was changed by another program; it stays as it is and the scan stops."
    }
    [IO.File]::Replace($Temporary, $Full, [NullString]::Value)
}

# The whole file again after every part: a value found late is redacted in
# what was read early, and an interrupted scan keeps a redacted file.
# $Output is the file of this scan: Path, Written (its last text) and Refused.
function Save-Report($Report, $Output, [string]$Target) {
    $text = ConvertTo-JsonText (Protect-Report $Report $Target)
    $full = [IO.Path]::GetFullPath([IO.Path]::Combine((Get-Location).Path, $Output.Path))
    # Its own temporary file, swapped in whole: a stop half way never leaves
    # a broken file under the name.
    $temporary = "$full.$PID.partial"
    try {
        [IO.File]::WriteAllText($temporary, $text, (New-Object Text.UTF8Encoding $false))
        Publish-Report $temporary $full $Output
        $Output.Written = $text
    } catch [IO.IOException], [UnauthorizedAccessException] {
        throw [IO.IOException]::new($FileErrorMessage, $_.Exception)
    } finally {
        if ([IO.File]::Exists($temporary)) { [IO.File]::Delete($temporary) }
    }
}

function Add-Entry($Report, [string]$Part, [string]$Request, $Result) {
    $entry = [ordered]@{ part = $Part; request = $Request }
    foreach ($key in $Result.Keys) { $entry[$key] = $Result[$key] }
    $Report.entries.Add($entry)
    return $entry
}

# -- the parts -----------------------------------------------------------------------

function Read-State($Telnet, $Report, [hashtable]$Baseline, [string]$Step) {
    foreach ($query in $StateQueries) {
        $lines = Send-TelnetQuery $Telnet $query
        [void](Add-Entry $Report 'state' "$Step $query" ([ordered]@{ lines = $lines }))
        foreach ($line in $lines) { Assert-Unchanged $line $Baseline }
    }
}

function Read-TelnetPart($Telnet, $Report, [hashtable]$Baseline) {
    foreach ($query in $TelnetQueries) {
        $lines = Send-TelnetQuery $Telnet $query
        [void](Add-Entry $Report 'telnet' $query ([ordered]@{ lines = $lines }))
        foreach ($line in $lines) { Assert-Unchanged $line $Baseline }
    }
}

function Read-HttpPart($Report, [string]$UrlHost) {
    $client = New-HttpClient $HttpTimeoutSeconds
    $base = "http://${UrlHost}:$HttpPort"
    foreach ($path in $HttpPages) { [void](Add-Entry $Report 'http' $path (Invoke-Http $client "$base$path" $null)) }
    foreach ($command in $AppCommands) {
        [void](Add-Entry $Report 'AppCommand' $command (Invoke-Http $client "$base/goform/AppCommand.xml" (Get-AppCommandBody $command)))
    }
    foreach ($command in $AppCommands0300.Keys) {
        $body = Get-AppCommand0300Body $command $AppCommands0300[$command]
        [void](Add-Entry $Report 'AppCommand0300' $command (Invoke-Http $client "$base/goform/AppCommand0300.xml" $body))
    }
    [void](Add-Entry $Report 'upnp' $UpnpPath (Invoke-Http $client "http://${UrlHost}:$UpnpPort$UpnpPath" $null))
    $bluetooth = Invoke-Http $client "http://${UrlHost}:$UpnpPort$BluetoothPath" $BluetoothBody $BluetoothAction
    if ($bluetooth.status -is [int]) { $bluetooth.answer = Get-BluetoothState $bluetooth.answer }
    [void](Add-Entry $Report 'bluetooth' 'GetBluetoothStatus' $bluetooth)
    [void](Add-Entry $Report 'dirac' $DiracPath (Invoke-Http $client "http://${UrlHost}:$DiracPort$DiracPath" $null))
}

function Find-WebControl($Client, [string]$UrlHost) {
    $candidates = @(
        @{ generation = 'new'; base = "http://${UrlHost}:$WebControlPort" },
        @{ generation = 'old'; base = "${OldWebControlScheme}://${UrlHost}:$OldWebControlPort" }
    )
    foreach ($candidate in $candidates) {
        $probe = Invoke-Http $Client "$($candidate.base)$WebControlProbe" $null
        if ($probe.status -is [int] -and $probe.status -ge 200 -and $probe.status -lt 300) { return $candidate }
    }
    return $null
}

function Read-WebPage($Client, $Telnet, $Report, [hashtable]$Baseline, [string]$Base, [string]$Area, [int]$Type) {
    $result = Invoke-Http $Client "$Base/ajax/$Area/get_config?type=$Type" $null
    $result.lines = Read-TelnetLines $Telnet $TelnetQuietMs $TelnetQuietMs
    [void](Add-Entry $Report $Area "$Type" $result)
    foreach ($line in $result.lines) { Assert-Unchanged $line $Baseline }
    return $result
}

function Read-WebControlPart($Telnet, $Report, [hashtable]$Baseline, [string]$UrlHost) {
    $client = New-HttpClient $WebControlTimeoutSeconds
    $found = Find-WebControl $client $UrlHost
    if (-not $found) { $Report.web_control = [ordered]@{ generation = 'none' }; return }
    $Report.web_control = [ordered]@{ generation = $found.generation }
    if ($found.generation -eq 'new') {
        foreach ($area in $NewWebControlPages.Keys) {
            foreach ($type in $NewWebControlPages[$area]) {
                $result = Read-WebPage $client $Telnet $Report $Baseline $found.base $area $type
                # The newer server answers an unknown type with 500 and goes on.
                if ($result.status -isnot [int]) { $Report.web_control.stopped = "no answer at $area $type"; return }
                Start-Sleep -Milliseconds $NewPagePauseMs
            }
        }
        return
    }
    $menus = [ordered]@{}
    $Report.web_control.areas = $menus
    $plan = [ordered]@{}
    foreach ($area in $OldWebControlAreas) {
        $html = Invoke-Http $client "$($found.base)/$area/$area.html" $null
        $scriptName = if ($html.status -eq 200) { Get-AreaScriptName $html.answer } else { $null }
        if (-not $scriptName) { $menus[$area] = [ordered]@{ problem = "no menu script ($($html.status))" }; continue }
        $script = Invoke-Http $client "$($found.base)/$area/$scriptName" $null
        if ($script.status -ne 200) { $menus[$area] = [ordered]@{ problem = "menu script $($script.status)" }; continue }
        $table = Get-ConfigTable $script.answer
        $menu = Read-WebPage $client $Telnet $Report $Baseline $found.base $area $MenuPage
        if ($menu.status -ne 200) { $Report.web_control.stopped = "$area $MenuPage answered $($menu.status)"; return }
        Start-Sleep -Milliseconds $OldPagePauseMs
        $offered = Get-OfferedPages $menu.answer $table
        $menus[$area] = [ordered]@{ config = $table; read = $offered.read; not_mapped = $offered.not_mapped; left_out = $offered.left_out }
        $plan[$area] = $offered.read
    }
    $plan['globals'] = $OldGlobalsPages
    foreach ($area in $plan.Keys) {
        foreach ($type in $plan[$area]) {
            $result = Read-WebPage $client $Telnet $Report $Baseline $found.base $area $type
            # One unanswered page is enough: the older server may be hanging.
            if ($result.status -ne 200) { $Report.web_control.stopped = "$area $type answered $($result.status)"; return }
            Start-Sleep -Milliseconds $OldPagePauseMs
        }
    }
}

# One HEOS line, within $HeosTimeoutMs of $Clock and at most
# $HeosMaxLineBytes long: a reply that trickles in byte by byte or never
# ends would keep a plain ReadLine waiting for good. $null when HEOS closed.
function Read-HeosLine($Connection, [Diagnostics.Stopwatch]$Clock) {
    while ($true) {
        $end = $Connection.Pending.IndexOf([byte]10)
        if ($end -ge 0) {
            $line = [Text.Encoding]::UTF8.GetString($Connection.Pending.ToArray(), 0, $end).TrimEnd("`r")
            $Connection.Pending.RemoveRange(0, $end + 1)
            return $line
        }
        if ($Connection.Pending.Count -ge $HeosMaxLineBytes) { throw 'HEOS sent a line longer than the scan reads.' }
        $remaining = $HeosTimeoutMs - $Clock.ElapsedMilliseconds
        if ($remaining -le 0) { throw 'HEOS did not finish its answer in time.' }
        $Connection.Stream.ReadTimeout = [int]$remaining
        $count = $Connection.Stream.Read($Connection.Buffer, 0, $Connection.Buffer.Length)
        if ($count -eq 0) { return $null }
        $chunk = New-Object byte[] $count
        [Array]::Copy($Connection.Buffer, $chunk, $count)
        $Connection.Pending.AddRange($chunk)
    }
}

function Read-HeosPart($Report, [string]$Target) {
    try { $client = New-TcpConnection $Target $HeosPort }
    catch { [void](Add-Entry $Report 'heos' 'connect' ([ordered]@{ status = 'no answer'; answer = $_.Exception.Message })); return }
    try {
        $stream = $client.GetStream()
        $connection = @{ Stream = $stream; Buffer = New-Object byte[] 8192; Pending = New-Object System.Collections.Generic.List[byte] }
        $ask = {
            param([string]$Request)
            $bytes = [Text.Encoding]::UTF8.GetBytes("heos://$Request`r`n")
            $stream.Write($bytes, 0, $bytes.Length)
            $clock = [Diagnostics.Stopwatch]::StartNew()
            for ($progress = 0; ; $progress++) {
                if ($progress -gt $HeosMaxProgress) { throw 'HEOS kept saying the command is under way.' }
                $line = Read-HeosLine $connection $clock
                if ($null -eq $line) { throw 'HEOS closed the connection.' }
                # A first answer may only say the command is under way; each such line
                # shows HEOS still works, so the time limit counts from the last one.
                if ($line -notmatch 'command under process') { break }
                $clock.Restart()
            }
            [void](Add-Entry $Report 'heos' $Request ([ordered]@{ status = 'ok'; answer = $line }))
            return $line
        }
        $players = & $ask 'player/get_players'
        foreach ($match in [regex]::Matches($players, '"pid"\s*:\s*(-?\d+)')) {
            foreach ($command in $HeosPlayerCommands) { [void](& $ask "player/$command`?pid=$($match.Groups[1].Value)") }
        }
        [void](& $ask 'group/get_groups')
        [void](& $ask 'browse/get_music_sources')
    } catch {
        [void](Add-Entry $Report 'heos' 'stopped' ([ordered]@{ status = 'no answer'; answer = $_.Exception.GetBaseException().Message }))
    } finally {
        $client.Close()
    }
}

function Invoke-Scan([string]$Target, [string]$Path) {
    $report = New-Report
    $urlHost = Get-UrlHost $Target
    $baseline = @{}
    $telnet = $null
    $output = @{ Path = $Path; Written = $null; Refused = $false }
    # An earlier capture may be the only one of its receiver.
    if (Test-Path -LiteralPath $Path) {
        $report.stopped = $ExistingFileMessage -f $Path
        Write-Host $report.stopped
        return $report
    }
    try {
        try { $telnet = Open-Telnet $Target }
        catch { throw "No Telnet connection to the receiver. Close Denon Control and other control apps, check the address, and try again." }
        Read-State $telnet $report $baseline 'before'
        if ($baseline['PW'] -eq 'PWSTANDBY') {
            $report.standby = $true
            Write-Host 'The receiver is in standby: many values stay empty. Switch it on for a full scan.'
        }
        Save-Report $report $output $Target
        Write-Host 'Reading HTTP ...'
        Read-HttpPart $report $urlHost
        Save-Report $report $output $Target
        Write-Host "Reading $($TelnetQueries.Count) Telnet values (about six minutes) ..."
        Read-TelnetPart $telnet $report $baseline
        Save-Report $report $output $Target
        Write-Host 'Reading the setup pages ...'
        Read-WebControlPart $telnet $report $baseline $urlHost
        Save-Report $report $output $Target
        Write-Host 'Reading HEOS ...'
        Read-HeosPart $report $Target
        Read-State $telnet $report $baseline 'after'
    } catch [System.OperationCanceledException] {
        $report.stopped = $_.Exception.Message
        Write-Host "Stopped: the $($_.Exception.Message). What was read so far is saved."
    } catch {
        $report.stopped = $_.Exception.Message
        # The screen may show the full system message, with the path.
        Write-Host $_.Exception.GetBaseException().Message
    } finally {
        if ($telnet) { $telnet.Client.Close() }
        # Without the receiver there is nothing to share: no file, not finished;
        # a file that is not this scan's own stays untouched.
        if ($telnet -and -not $output.Refused) {
            $report.finished = (Get-Date).ToString('s')
            $summary = Get-Summary $report.entries $Target
            $report.functions = $summary.functions
            $report.unknown = $summary.unknown
            Save-Report $report $output $Target
        }
    }
    return $report
}

# Dot-sourced by the tests: only the functions.
if ($MyInvocation.InvocationName -ne '.') {
    if (-not $HostName -and $env:DENON_SCAN_HOST) { $HostName = $env:DENON_SCAN_HOST }
    # The prompt keeps a pasted space.
    $HostName = $HostName.Trim()
    if (-not $HostName) {
        Write-Host 'No address given: start again and enter the IP address of the receiver.'
        exit 1
    }
    $report = Invoke-Scan $HostName $OutFile
    if (-not $report.finished) { exit 2 }
    Write-Host "$($report.entries.Count) answers written to $OutFile."
    Get-SummaryText $report | ForEach-Object { Write-Host $_ }
    Write-Host 'Addresses, serial numbers and the names the scan recognizes are replaced; look through the file before you share it.'
    if ($report.stopped) { exit 2 }
}
