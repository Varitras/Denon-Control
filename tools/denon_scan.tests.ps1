<#
Offline checks of denon_scan.ps1: the read-only guard, the stop when the
receiver changes, which setup pages are read, redaction, the JSON writer,
and whole scans against a fake receiver on the loopback address. Exits 1
and names each failed check.

    pwsh -NoProfile -File tools/denon_scan.tests.ps1
#>
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'denon_scan.ps1')

$script:Failures = New-Object System.Collections.Generic.List[string]
$script:Checks = 0

function Assert-True([bool]$Condition, [string]$Name) {
    $script:Checks++
    if (-not $Condition) { $script:Failures.Add($Name) }
}

function Test-Throws([scriptblock]$Action) {
    try { & $Action; return $false } catch { return $true }
}

function Test-ValidJson([string]$Text) {
    # An independent parser where there is one, so the tool does not vouch
    # for its own output.
    if ($PSVersionTable.PSVersion.Major -lt 6) {
        try { [void]($Text | ConvertFrom-Json); return $true } catch { return $false }
    }
    try {
        [System.Text.Json.JsonDocument]::Parse($Text).Dispose()
        return $true
    } catch {
        return $false
    }
}

# -- read only ---------------------------------------------------------------------

foreach ($query in @('SSQSNAM ?', 'MEMORY ?', 'CVZRL ?', 'formiPhoneAppPower ?', 'NSRBT ?', 'SYRST ?', 'RCKSK ?',
        'SYPANEL LOCK ?', 'SYREMOTE LOCK ?', 'SYMNLOCK ?', 'PWON', 'MV50', 'SSSPCCEN NON', 'PSDIRAC ? ')) {
    Assert-True (Test-Throws { Assert-ReadOnlyQuery $query }) "'$query' is refused"
}
foreach ($query in $TelnetQueries + $StateQueries) {
    Assert-True (-not (Test-Throws { Assert-ReadOnlyQuery $query })) "'$query' passes the guard"
}
Assert-True ($TelnetQueries.Count -eq @($TelnetQueries | Sort-Object -Unique).Count) 'no query is asked twice'
foreach ($command in $AppCommands + @($AppCommands0300.Keys)) {
    Assert-True ($command.StartsWith('Get') -and $command -notmatch 'Lock|QuickSelect|Update|Firmware') "$command only reads"
}

# -- everything the app reads ------------------------------------------------------------

# The scan fell behind the app once: a function added there went unnoticed here.
$protocolSource = Join-Path $PSScriptRoot '../crates/denon-protocol/src'
$isRepository = Test-Path -LiteralPath $protocolSource
Assert-True ($isRepository -or -not (Test-Path (Join-Path $PSScriptRoot '../Cargo.toml'))) 'the protocol sources are found'
if ($isRepository) {
    $sourceText = @(Get-ChildItem -LiteralPath $protocolSource -Recurse -Filter '*.rs' | ForEach-Object { [IO.File]::ReadAllText($_.FullName) }) -join "`n"
    $appQueries = @([regex]::Matches($sourceText, '"([A-Z][A-Z0-9/ .:]*\?)"') | ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique)
    Assert-True ($appQueries.Count -gt 100) "the app's queries are found: $($appQueries.Count)"
    # The sources also name what must never be sent.
    $appQueries = @($appQueries | Where-Object { -not (Test-Throws { Assert-ReadOnlyQuery $_ }) })
    $missing = @($appQueries | Where-Object { $TelnetQueries -notcontains $_ -and $StateQueries -notcontains $_ })
    Assert-True ($missing.Count -eq 0) "the scan asks all the app asks: $($missing -join ', ')"
    $availability = [IO.File]::ReadAllText((Join-Path $protocolSource 'sound_detail_availability.rs'))
    $pairs = @([regex]::Matches($availability, '\(\s*"(Get\w+)",\s*"(\w+)"'))
    Assert-True ($pairs.Count -gt 10) "the app's sound detail parameters are found: $($pairs.Count)"
    foreach ($pair in $pairs) {
        $command = $pair.Groups[1].Value
        $parameter = $pair.Groups[2].Value
        Assert-True (@($AppCommands0300[$command]) -contains $parameter) "the scan asks $command for '$parameter'"
    }
}

# -- which functions the receiver has ----------------------------------------------------

$listed = @($AppFunctions.Values | ForEach-Object { $_ })
$unknown = @($listed | Where-Object { $TelnetQueries -notcontains $_ })
Assert-True ($unknown.Count -eq 0) "every function is told by a query of the scan: $($unknown -join ', ')"
$functionEntries = @(
    [ordered]@{ part = 'telnet'; request = 'PSDIRAC ?'; lines = @('PSDIRAC OFF') },
    [ordered]@{ part = 'telnet'; request = 'SPPR ?'; lines = @() },
    # Lines of something else, or a list without an entry, are no answer.
    [ordered]@{ part = 'telnet'; request = 'PSHEQ ?'; lines = @('SYSMI Stereo') },
    [ordered]@{ part = 'telnet'; request = 'SSTO1 ?'; lines = @('SSTO1 END') },
    [ordered]@{ part = 'telnet'; request = 'OPALS ?'; lines = @() },
    [ordered]@{ part = 'telnet'; request = 'SSALS ?'; lines = @('SSALSSET OFF') },
    # This end line has no space.
    [ordered]@{ part = 'telnet'; request = 'SSAEQEAC ?'; lines = @('SSAEQEACEND') },
    # Silent when asked, told while a page was read.
    [ordered]@{ part = 'telnet'; request = 'SS4SF ?'; lines = @() },
    [ordered]@{ part = 'video'; request = '3'; status = 200; answer = '<x/>'; lines = @('SS4SFMRC OFF', 'PSBSC 00') },
    [ordered]@{ part = 'state'; request = 'before Z2?'; lines = @('Z2OFF') },
    # The transmitter's power says nothing about headphones, a second output nothing about the first.
    [ordered]@{ part = 'telnet'; request = 'OPTXM ?'; lines = @('OPTXM ACT', 'OPTXM END') },
    [ordered]@{ part = 'telnet'; request = 'TR?'; lines = @('TR2 OFF') },
    # The highest resolution is no limit.
    [ordered]@{ part = 'telnet'; request = 'SYHDDMAX ?'; lines = @('SYHDDMAXBD 4K18G') },
    [ordered]@{ part = 'telnet'; request = 'SYHDDHDR ?'; lines = @() }
)
$functions = Get-AppFunctions $functionEntries
foreach ($expected in @(@('Dirac Live', 'yes'), @('Speaker presets', 'no answer'), @('Headphone EQ', 'no answer'),
        @('Trigger output assignment', 'no answer'), @('Auto Lip Sync', 'yes'), @('Bass Sync', 'not asked'),
        @('Graphic EQ curves', 'no answer'), @('4K format of all inputs', 'yes'), @('4K/8K format per input', 'not asked'), @('Zone 2', 'yes'),
        @('Bluetooth headphones', 'no answer'), @('Trigger output', 'no answer'),
        @('HDMI limits per input', 'no answer'), @('Highest resolution per input', 'yes'))) {
    Assert-True ($functions[$expected[0]] -eq $expected[1]) "$($expected[0]) is '$($expected[1])': $($functions[$expected[0]])"
}

# -- what the project does not know yet ---------------------------------------------------

$unknownEntries = @(
    [ordered]@{ part = 'telnet'; request = 'PSBAS ?'; lines = @('PSBAS 50', 'QQNEWFL 495', 'R1Synthetic Room') },
    # Sent unasked while a page was read; the second line of a list adds nothing.
    [ordered]@{ part = 'video'; request = '3'; status = 200; answer = '<x/>'; lines = @('SSZZZ ON', 'QQNEWFL 50', 'SSTTLFL 50') },
    [ordered]@{ part = 'http'; request = '/goform/Deviceinfo.xml'; status = 200; answer = '<Device_Info><FuncName>AudioDelay</FuncName><FuncName>HologramMode</FuncName><Commands><GetHologram>1</GetHologram><SetHologram>1</SetHologram><GetZoneName>1</GetZoneName></Commands></Device_Info>' },
    [ordered]@{ part = 'audio'; request = '1'; status = 200; answer = '<listSetupMenu><Audyssey>3</Audyssey><DACFilter layer1="DAC Filter">3</DACFilter><BilingualMode>1</BilingualMode></listSetupMenu>'; lines = @() },
    # An entry the receiver only shows while the transmitter is on.
    [ordered]@{ part = 'option'; request = '1'; status = 200; answer = '<ListOptionMenu><BluetoothTransmitter>3</BluetoothTransmitter></ListOptionMenu>'; lines = @() },
    # A page that is no menu: its values are settings, not entries.
    [ordered]@{ part = 'control'; request = '1'; status = 200; answer = '<MainZone><Hologram>3</Hologram></MainZone>'; lines = @() }
)
$unknown = Get-Unknown $unknownEntries
Assert-True (($unknown.telnet -join ', ') -eq 'QQNEWFL (telnet PSBAS ?), SSZZZ (video 3)') "unknown Telnet lines are listed once, without their value: $($unknown.telnet -join ', ')"
Assert-True (($unknown.functions -join ', ') -eq 'HologramMode') "unknown functions of the device info: $($unknown.functions -join ', ')"
Assert-True (($unknown.commands -join ', ') -eq 'GetHologram, SetHologram') "unknown commands of the device info: $($unknown.commands -join ', ')"
Assert-True (($unknown.menu_entries -join ', ') -eq 'audio/DACFilter') "unknown menu entries the receiver offers: $($unknown.menu_entries -join ', ')"

# Unredacted, as the scan sees it: both receivers the lists were made from offer this entry.
$networkMenu = [ordered]@{ part = 'network'; request = '1'; status = 200; answer = '<listSetupMenu><FriendlyName>3</FriendlyName><RoonReady>3</RoonReady></listSetupMenu>'; lines = @() }
Assert-True (@((Get-Unknown @($networkMenu)).menu_entries).Count -eq 0) 'the entries of the known receivers are not new'
if ($isRepository) {
    $fixtures = Join-Path $PSScriptRoot '../crates/denon-protocol/tests/fixtures/telnet'
    $recorded = @(Get-ChildItem -LiteralPath $fixtures -Filter '*.txt' | ForEach-Object { [IO.File]::ReadAllLines($_.FullName) } | Where-Object { $_ })
    Assert-True ($recorded.Count -gt 500) "the recorded lines are found: $($recorded.Count)"
    $reported = @((Get-Unknown @([ordered]@{ part = 'telnet'; request = 'x'; lines = $recorded })).telnet)
    Assert-True ($reported.Count -eq 0) "no recorded line counts as new: $($reported -join ', ')"
}
# A line can lose its beginning; the rest may be a name or a serial number.
$bareName = @(
    [ordered]@{ part = 'telnet'; request = 'NSFRN ?'; lines = @('NSFRN SYNTHROOM DENON') },
    [ordered]@{ part = 'telnet'; request = 'PSBAS ?'; lines = @('SYNTHROOM DENON', 'ABC1234567890', '00:500:500') }
)
$summary = Get-Summary $bareName ''
Assert-True (@($summary.unknown.telnet).Count -eq 0) "no part of a name or number is listed as new: $($summary.unknown.telnet -join ', ')"

# -- lines nobody asked for ---------------------------------------------------------------

# They come under any query and while a page is read, each with something personal.
$personal = [ordered]@{
    'R1Synthetic Lounge' = 'R1 [redacted]'; 'R2Synthetic Den' = 'R2 [redacted]'; 'R3Bob' = 'R3 [redacted]'
    'SSQS1QSN Demo Movie' = 'SSQS1QSN [redacted]'; 'SSQS4QSN Bob' = 'SSQS4QSN [redacted]'
    'VIALLPRODUCTID:0001000001' = 'VIALLPRODUCTID [redacted]'; 'VIALLRSTR:0000001' = 'VIALLRSTR [redacted]'
    'VIALLS/N.QQ1234' = 'VIALLS/N [redacted]'; 'NSET1PDN 198.51.100.7' = 'NSET1PDN [redacted]'
    # Defaults and settings tell nothing about anyone.
    'R1MAIN ZONE' = 'R1MAIN ZONE'; 'R2ZONE2' = 'R2ZONE2'; 'SSQS1QSN Quick Select 1' = 'SSQS1QSN Quick Select 1'
    'SSQS1VOL ON' = 'SSQS1VOL ON'; 'SSQS1 END' = 'SSQS1 END'; 'NSET1DHC OFF' = 'NSET1DHC OFF'; 'VIALLDSP:39.30' = 'VIALLDSP:39.30'
}
$personalReport = New-Report
[void](Add-Entry $personalReport 'telnet' 'ZM?' ([ordered]@{ lines = @($personal.Keys) }))
[void](Add-Entry $personalReport 'video' '3' ([ordered]@{ status = 200; answer = '<Text>Synthetic Lounge</Text><Zone>ZONE2</Zone>'; lines = @('R1Synthetic Lounge') }))
$protectedPersonal = Protect-Report $personalReport ''
$kept = @($protectedPersonal.entries[0].lines)
$position = 0
foreach ($line in $personal.Keys) {
    Assert-True ($kept[$position] -eq $personal[$line]) "'$line' becomes '$($personal[$line])': $($kept[$position])"
    $position++
}
Assert-True ($protectedPersonal.entries[1].lines[0] -eq 'R1 [redacted]') 'a name is hidden in the lines of a page, too'
Assert-True ($protectedPersonal.entries[1].answer -eq "<Text>$Redacted</Text><Zone>ZONE2</Zone>") "a copy of the name goes, a default one stays: $($protectedPersonal.entries[1].answer)"

# -- Bluetooth headphones ----------------------------------------------------------------

# The answer names the headphones and their address; only the state is kept.
$bluetoothAnswer = '<s:Envelope><BTConfig>&lt;BluetoothStatus&gt;&lt;connectedStatus&gt;CONNECTED&lt;/connectedStatus&gt;&lt;connectedDevice&gt;&lt;name&gt;Synthetic Ears&lt;/name&gt;&lt;/connectedDevice&gt;&lt;hasPairedDevices&gt;1&lt;/hasPairedDevices&gt;&lt;connectionType&gt;TX&lt;/connectionType&gt;&lt;/BluetoothStatus&gt;</BTConfig></s:Envelope>'
$bluetoothState = Get-BluetoothState $bluetoothAnswer
Assert-True ($bluetoothState -eq 'connectedStatus=CONNECTED connectionType=TX hasPairedDevices=1') "only the Bluetooth state is kept: $bluetoothState"
Assert-True ((Get-BluetoothState '<html>Synthetic Ears</html>') -eq '') 'an answer without a state keeps nothing'

# -- stop when the receiver changes -----------------------------------------------------

$baseline = @{}
foreach ($line in @('PWON', 'ZMON', 'SIMPLAY', 'MV44', 'MUOFF', 'Z2OFF')) { Assert-Unchanged $line $baseline }
foreach ($same in @('MV44', 'MVMAX 98', 'ZMON', 'Z2OFF', 'Z2MPLAY', 'PSDIRAC SLOT1', 'SSINFMO1RES 1080p')) {
    Assert-True (-not (Test-Throws { Assert-Unchanged $same $baseline })) "'$same' does not stop the scan"
}
foreach ($changed in @('MV45', 'MV445', 'PWSTANDBY', 'ZMOFF', 'SITV', 'MUON', 'Z2ON')) {
    $stops = $false
    try { Assert-Unchanged $changed $baseline.Clone() } catch [System.OperationCanceledException] { $stops = $true }
    Assert-True $stops "'$changed' stops the scan"
}
Assert-Unchanged 'Z3OFF' $baseline
Assert-True ($baseline['Z3'] -eq 'Z3OFF') 'a zone first seen joins the baseline'

# -- which setup pages the older Web Control gets asked for ---------------------------

$areaHtml = '<script type="text/javascript" src="../jquery.js"></script><script type="text/javascript" src="../GlobalsServerInterface.js"></script><script type="text/javascript" src="AudioServerInterface.js"></script>'
Assert-True ((Get-AreaScriptName $areaHtml) -eq 'AudioServerInterface.js') "the area's own script, not the shared one: $(Get-AreaScriptName $areaHtml)"
Assert-True ($null -eq (Get-AreaScriptName '<script src="../GlobalsServerInterface.js"></script>')) 'no own script, no pages'

$config = Get-ConfigTable 'a={CONFIG_SETUPMENU:"1",CONFIG_CENTERLEVELADJUST:"2",CONFIG_SURRONDPARAMETER:"4",CONFIG_4KSIGNALFORMAT:"8",CONFIG_2CHPLAYBACK:"9",CONFIG_SPEAKER_PRESET:"11",CONFIG_4K8KSIGNALFORMAT_PERINPUT:"14",CONFIG_FIRMWARE:"16",CONFIG_BILINGUALMODE:"7",CONFIG_OPTION_DEFULT:"0",CONFIG_CENTERLEVELADJUST:"99"}'
Assert-True (-not $config.Contains('OPTION_DEFULT')) 'option numbers are no page types'
Assert-True ($config['CENTERLEVELADJUST'] -eq 2) "the first definition counts: $($config['CENTERLEVELADJUST'])"
$menu = '<?xml version="1.0" encoding="utf-8"?><listSetupMenu><CenterLevelAdjust>3</CenterLevelAdjust><SurroundParameter gray="1">2</SurroundParameter><FourKSignalFormat>3</FourKSignalFormat><TwoChPlayback gray="0">3</TwoChPlayback><SpeakerPreset>2</SpeakerPreset><FourKEightKSignalFormatPerInput>3</FourKEightKSignalFormatPerInput><BilingualMode>1</BilingualMode><Firmware>3</Firmware><WirelessSpeakerSetup>3</WirelessSpeakerSetup><AdvancedSetup>0</AdvancedSetup></listSetupMenu>'
$offered = Get-OfferedPages $menu $config
Assert-True ((@($offered.read) -join ',') -eq '2,4,8,9,11,14') "offered and greyed entries are read, by the receiver's numbers: $(@($offered.read) -join ',')"
Assert-True ((@($offered.not_mapped) -join ',') -eq 'WirelessSpeakerSetup') "an entry without a number is not read: $(@($offered.not_mapped) -join ',')"
Assert-True ((@($offered.left_out) -join ',') -eq 'Firmware') "the firmware entry is left out: $(@($offered.left_out) -join ',')"
Assert-True (@($offered.read) -notcontains 7) 'an entry not offered is not read'

foreach ($area in $NewWebControlPages.Keys) {
    Assert-True ($area -ne 'advanced') 'the newer diagnostics area is not read'
}
foreach ($page in @('network 7', 'network 14', 'general 11', 'general 14', 'general 21', 'general 22', 'general 24', 'globals 8', 'audio 15', 'video 15', 'inputs 7')) {
    $area, $type = $page -split ' '
    Assert-True (@($NewWebControlPages[$area]) -notcontains [int]$type) "newer page $page is not read"
}

# -- redaction ------------------------------------------------------------------------

function Protect-One([string]$Text, [string]$Part = 'http', [string]$Request = '/x', [string]$Target = '') {
    $entry = [ordered]@{ part = $Part; request = $Request; answer = $Text }
    return (Protect-Entries @($entry) $Target)[0].answer
}

$xmlCases = [ordered]@{
    'the friendly name'      = @('<Network><FriendlyName>Synthetic Lounge</FriendlyName></Network>', 'Synthetic Lounge')
    'a MAC without colons'   = @('<MacAddress><Ethernet>0A1B2C3D4E5F</Ethernet><WiFi>0A1B2C3D4E60</WiFi></MacAddress>', '0A1B2C3D4E')
    'a renamed source'       = @('<Source><Default>TV Audio</Default><Rename>Synthetic Box</Rename></Source>', 'Synthetic Box')
    'a source name'          = @('<SourceList><Zone><Source><Name>Synthetic Deck</Name></Source></Zone></SourceList>', 'Synthetic Deck')
    'the network name'       = @('<Network><SSID>SyntheticNet</SSID></Network>', 'SyntheticNet')
    'a private address'      = @('<Info><Ip>192.168.7.21</Ip><Gw>10.1.2.3</Gw><X>172.20.0.4</X></Info>', '192.168')
    'a MAC with colons'      = @('<Info>02:00:00:00:00:01</Info>', '02:00:00:00:00:01')
    'an IPv6 address'        = @('<Info>fe80::1a2b:3c4d:5e6f:7a8b</Info>', 'fe80')
    'a serial number'        = @('<Data>ABCD123456789</Data>', 'ABCD123456789')
    'an e-mail address'      = @('<Data>someone@example.org</Data>', 'example.org')
}
foreach ($name in $xmlCases.Keys) {
    $text, $secret = $xmlCases[$name]
    $out = Protect-One $text
    Assert-True (-not $out.Contains($secret)) "$name is redacted: $out"
}
$kept = Protect-One '<Info><Dts>3.90.50.82</Dts><Default>TV Audio</Default><Model>AVR-X9999H</Model><Dns>8.8.8.8</Dns></Info>'
foreach ($word in @('3.90.50.82', 'TV Audio', 'AVR-X9999H', '8.8.8.8')) { Assert-True ($kept.Contains($word)) "'$word' stays: $kept" }

$zones = Protect-One '<rx><cmd><zone1>Synthetic Main</zone1><zone2>Synthetic Patio</zone2></cmd></rx>' 'AppCommand' 'GetZoneName'
Assert-True (-not $zones.Contains('Synthetic')) "zone names from the app command are redacted: $zones"
$zoneRename = Protect-One '<ZoneRename><MainZone>Synthetic Main</MainZone><Zone2>Synthetic Patio</Zone2></ZoneRename>' 'globals' '6'
Assert-True (-not $zoneRename.Contains('Synthetic')) "zone names from the setup page are redacted: $zoneRename"

$telnetEntry = [ordered]@{ part = 'telnet'; request = 'x'; lines = @('NSFRN Synthetic Lounge', 'SSFUNSAT/CBL Synthetic Box', 'PCDLSSL1NAMESP1 Synthetic Filter', 'SSTIZ Europe/Synthetic', 'SSFUNBD', 'MV44', 'SSINFFRMDTS 3.90.50.82') }
$telnetOut = (Protect-Entries @($telnetEntry) '')[0].lines
Assert-True (($telnetOut -join '|') -eq "NSFRN $Redacted|SSFUNSAT/CBL $Redacted|PCDLSSL1NAMESP1 $Redacted|SSTIZ $Redacted|SSFUNBD|MV44|SSINFFRMDTS 3.90.50.82") "Telnet names are redacted, codes stay: $($telnetOut -join '|')"

# Dirac slot names come in two forms, padded, and may arrive while another
# query waits; a zone or slot name shown elsewhere goes there too, even when
# the Dirac page did not answer.
$padding = ' ' * 40
$telnetNames = @(
    [ordered]@{ part = 'telnet'; request = 'MS?'; lines = @('MSSTEREO', "OPDLSSL1NAME Qzv7$padding", 'OPDLSSL1IMP ON', 'OPDLSSL1TYP ART', 'OPDLSSL2NAMEQzv8 Room', 'OPDLSSL3NAME') },
    [ordered]@{ part = 'telnet'; request = 'PCDLSSL1NAMESP1 ?'; lines = @("PCDLSSL1NAMESP1 Qzv7$padding", "PCDLSSL2NAMESP2 Qzv9 Hall$padding") },
    [ordered]@{ part = 'telnet'; request = 'Z2NAME ?'; lines = @('Z2NAME Synthetic Patio', "Z3NAME Qzv6 Den$padding") },
    [ordered]@{ part = 'http'; request = '/x'; answer = '<Info><Text>Qzv7</Text><Text>Qzv8 Room</Text><Text>Qzv9 Hall   </Text><Zone>Synthetic Patio</Zone><Zone>Qzv6 Den</Zone></Info>' },
    [ordered]@{ part = 'dirac'; request = '/api/list-slots'; status = 'no answer'; answer = 'No connection could be made.' }
)
$telnetNamesOut = Protect-Entries $telnetNames ''
$telnetNamesText = ConvertTo-JsonText $telnetNamesOut
Assert-True (-not $telnetNamesText.Contains('Qzv') -and -not $telnetNamesText.Contains('Synthetic')) "Dirac slot and zone names from Telnet are redacted everywhere: $telnetNamesText"
Assert-True (($telnetNamesOut[0].lines -join '|') -eq "MSSTEREO|OPDLSSL1NAME $Redacted|OPDLSSL1IMP ON|OPDLSSL1TYP ART|OPDLSSL2NAME $Redacted|OPDLSSL3NAME") "a Dirac slot keeps its number, filter state and type: $($telnetNamesOut[0].lines -join '|')"

$heosPlayer = Protect-One '{"payload": [{"name": "Synthetic Lounge", "pid": 12, "model": "AVR-X9999H", "ip": "192.168.7.21", "serial": "XYZ12"}]}' 'heos' 'player/get_players'
Assert-True (-not $heosPlayer.Contains('Synthetic') -and -not $heosPlayer.Contains('XYZ12') -and $heosPlayer.Contains('AVR-X9999H')) "HEOS player name and serial are redacted, the model stays: $heosPlayer"
$heosSources = Protect-One '{"payload": [{"name": "Spotify", "service_username": "someone"}]}' 'heos' 'browse/get_music_sources'
Assert-True ($heosSources.Contains('Spotify') -and -not $heosSources.Contains('someone')) "music service names stay, the account goes: $heosSources"
$dirac = Protect-One '{"slots": [{"name": "Synthetic Filter", "description": "Synthetic Room", "path": "C:/Synthetic"}]}' 'dirac' '/api/list-slots'
Assert-True (-not $dirac.Contains('Synthetic')) "Dirac filter names are redacted: $dirac"

$shared = @(
    [ordered]@{ part = 'upnp'; request = '/u'; answer = '<root><friendlyName>Synthetic Lounge</friendlyName><modelName>AVR-X9999H</modelName><serialNumber>SN-SYNTH-0001</serialNumber></root>' },
    [ordered]@{ part = 'telnet'; request = 'x'; lines = @('SSINFINA Synthetic Lounge online') },
    [ordered]@{ part = 'http'; request = '/d'; answer = '<Device><Text>serial SN-SYNTH-0001</Text><ModelName>AVR-X9999H</ModelName></Device>' },
    [ordered]@{ part = 'http'; request = '/e'; answer = '<Device><friendlyName>AVR-X9999H</friendlyName></Device>' }
)
$sharedOut = Protect-Entries $shared 'receiver.example'
$sharedText = ConvertTo-JsonText $sharedOut
Assert-True (-not $sharedText.Contains('Synthetic Lounge') -and -not $sharedText.Contains('SN-SYNTH-0001')) "a name or serial found once is redacted everywhere: $sharedText"
Assert-True ($sharedText.Contains('AVR-X9999H')) "a friendly name equal to the model leaves the model: $sharedText"
# Names the receiver took from a connected device or that were given to a
# source turn up on other pages and in the device information too.
$renamed = @(
    [ordered]@{ part = 'inputs'; request = '3'; answer = '<SourceRename><Source index="1"><Default>CBL/SAT</Default><Rename>Synthetic Box</Rename><Auto>Synthetic Box</Auto></Source><Source index="4"><Default>Game</Default><Rename>Game</Rename><Auto>SyntheticPlayer</Auto></Source><Source index="7"><Default>AUX1</Default><Rename>AUX1</Rename><Auto>PC</Auto></Source></SourceRename>' },
    [ordered]@{ part = 'video'; request = '3'; answer = '<List><HDMI1>Synthetic Box</HDMI1><HDMI3>Blu-ray</HDMI3><HDMI4>SyntheticPlayer</HDMI4><Front>AUX1</Front></List>' },
    [ordered]@{ part = 'http'; request = '/goform/Deviceinfo.xml'; answer = '<Value><DispName>Synthetic Box</DispName><DispName>Game</DispName><DispName>PC</DispName></Value>' },
    [ordered]@{ part = 'general'; request = '6'; answer = '<ZoneRename><Zone index="1"><Rename>MAIN ZONE</Rename></Zone><Zone index="2"><Rename>ZONE2</Rename></Zone></ZoneRename>' },
    [ordered]@{ part = 'general'; request = '1'; answer = '<listSetupMenu><ZONE2Setup>3</ZONE2Setup></listSetupMenu><Zone>MAIN ZONE</Zone>' }
)
$renamedText = ConvertTo-JsonText (Protect-Entries $renamed '')
foreach ($name in @('Synthetic Box', 'SyntheticPlayer', '>PC<')) {
    Assert-True (-not $renamedText.Contains($name)) "a source name '$name' is redacted wherever it shows: $renamedText"
}
foreach ($default in @('Blu-ray', '>Game<', 'AUX1', 'ZONE2Setup', 'MAIN ZONE')) {
    Assert-True ($renamedText.Contains($default)) "the default name '$default' stays: $renamedText"
}

# The newer server may answer the rename page with 500: lists that show
# source names must not need it to hide a given name.
$passThroughOnly = Protect-One '<HDMISetup><PassThroughSource display="2"><Source>7</Source><List><HDMI1>Synthetic Box</HDMI1></List></PassThroughSource></HDMISetup>' 'video' '3'
Assert-True (-not $passThroughOnly.Contains('Synthetic') -and $passThroughOnly.Contains('<Source>7</Source>')) "a pass-through source name without the rename page is redacted: $passThroughOnly"
$passThroughAttributes = Protect-One '<HDMISetup><PassThroughSource display="2"><List><HDMI1 display="2">Synthetic Box</HDMI1></List></PassThroughSource></HDMISetup>' 'video' '3'
Assert-True (-not $passThroughAttributes.Contains('Synthetic') -and $passThroughAttributes.Contains('<HDMI1 display="2">')) "a pass-through entry with attributes is redacted too: $passThroughAttributes"
$shortcutOnly = Protect-One '<Device_Info><Shortcut><Category>4</Category><DispName>Synthetic Box</DispName><FuncName>CBL/SAT</FuncName></Shortcut><Shortcut><Category>3</Category><DispName>Quick Select 1</DispName><FuncName>Quick Select1</FuncName></Shortcut></Device_Info>' 'http' '/goform/Deviceinfo.xml'
Assert-True (-not $shortcutOnly.Contains('Synthetic') -and $shortcutOnly.Contains('Quick Select 1')) "a shortcut's given name without the rename page is redacted, its own name stays: $shortcutOnly"
$renameCommandOnly = @(
    [ordered]@{ part = 'AppCommand'; request = 'GetRenameSource'; answer = '<rx><cmd><functionrename><list><name>CBL/SAT</name><rename>Synthetic Box   </rename></list><list><name>CD</name><rename>CD              </rename></list></functionrename></cmd></rx>' },
    [ordered]@{ part = 'http'; request = '/goform/formMainZone_MainZoneXmlStatusLite.xml'; answer = '<item><InputFuncSelect><value>Synthetic Box</value></InputFuncSelect></item>' },
    [ordered]@{ part = 'telnet'; request = 'SSINFINA ?'; lines = @('SSINFINA Synthetic Box') }
)
$renameCommandText = ConvertTo-JsonText (Protect-Entries $renameCommandOnly '')
Assert-True (-not $renameCommandText.Contains('Synthetic')) "a name given in the app's rename list is redacted everywhere: $renameCommandText"

# HEOS numbers each player for good: the same number in two shared files
# would link them. Each file gets its own numbering, the same player the
# same placeholder throughout it.
$players = @(
    [ordered]@{ part = 'heos'; request = 'player/get_players'; answer = '{"heos": {"message": ""}, "payload": [{"name": "A", "pid": -2109430578, "gid": 99887766}, {"name": "B", "pid": 1234567}]}' },
    [ordered]@{ part = 'heos'; request = 'player/get_volume?pid=-2109430578'; answer = '{"heos": {"message": "pid=-2109430578&level=30"}}' },
    [ordered]@{ part = 'heos'; request = 'group/get_groups'; answer = '{"payload": [{"gid": "99887766", "players": [{"pid": "1234567"}]}]}' }
)
$playersText = ConvertTo-JsonText (Protect-Entries $players '')
foreach ($id in @('2109430578', '1234567', '99887766')) {
    Assert-True (-not $playersText.Contains($id)) "HEOS id $id is replaced: $playersText"
}
$firstPlayer = [regex]::Matches($playersText, 'player-\d+') | ForEach-Object { $_.Value } | Select-Object -First 1
if (-not $firstPlayer) { $firstPlayer = "no placeholder" }
Assert-True (([regex]::Matches($playersText, [regex]::Escape($firstPlayer))).Count -eq 3) "one player keeps one placeholder in requests, messages and answers: $playersText"
Assert-True ($playersText.Contains('level=30')) "the rest of a HEOS message stays: $playersText"

# An id is replaced only where it stands as a pid or gid: the same number may
# be a volume, a music service, an offset or a part of a version.
$idCollisions = @(
    [ordered]@{ part = 'heos'; request = 'player/get_players'; answer = '{"payload": [{"name": "A", "pid": 5, "gid": -7, "version": "3.34.5"}, {"name": "B", "pid": 1234567890123}]}' },
    [ordered]@{ part = 'heos'; request = 'player/get_volume?pid=5'; answer = '{"heos": {"command": "player/get_volume", "message": "pid=5&level=5"}}' },
    [ordered]@{ part = 'heos'; request = 'group/get_groups'; answer = '{"payload": [{"gid": "-7", "players": [{"pid": "5"}, {"pid": "1234567890123"}], "offset": -7, "duration": 1234567890123}]}' },
    [ordered]@{ part = 'heos'; request = 'browse/get_music_sources'; answer = '{"payload": [{"name": "Spotify", "sid": 5, "available": "true"}]}' }
)
$idCollisionsOut = Protect-Entries $idCollisions ''
$idAnswers = @(
    "{`"payload`": [{`"name`": `"$Redacted`", `"pid`": `"player-1`", `"gid`": `"group-1`", `"version`": `"3.34.5`"}, {`"name`": `"$Redacted`", `"pid`": `"player-2`"}]}",
    '{"heos": {"command": "player/get_volume", "message": "pid=player-1&level=5"}}',
    '{"payload": [{"gid": "group-1", "players": [{"pid": "player-1"}, {"pid": "player-2"}], "offset": -7, "duration": 1234567890123}]}',
    '{"payload": [{"name": "Spotify", "sid": 5, "available": "true"}]}'
)
for ($index = 0; $index -lt $idAnswers.Count; $index++) {
    $answer = $idCollisionsOut[$index].answer
    Assert-True ((Test-ValidJson $answer) -and $answer -ceq $idAnswers[$index]) "a HEOS id leaves equal numbers of other fields: $answer"
}
Assert-True ($idCollisionsOut[1].request -eq 'player/get_volume?pid=player-1') "a HEOS id in a request is replaced: $($idCollisionsOut[1].request)"

$diracPage = Protect-One '<Distances mode="diracmenulock"><Unit>3</Unit><Dirac display="3">Synthetic Filter</Dirac></Distances>' 'speakers' '4'
Assert-True (-not $diracPage.Contains('Synthetic') -and $diracPage.Contains('<Dirac display="3">')) "a Dirac filter name on a setup page is redacted: $diracPage"

# Redacting names must leave the XML whole, so the file can still be parsed.
$zoneXml = Protect-One '<rx><cmd><zone1>Synthetic Main</zone1><zone2>Synthetic Patio</zone2></cmd></rx>' 'AppCommand' 'GetZoneName'
Assert-True ($zoneXml -eq "<rx><cmd><zone1>$Redacted</zone1><zone2>$Redacted</zone2></cmd></rx>") "only the text of a name answer goes, not its elements: $zoneXml"
$renameXml = Protect-One "<rx>`n<cmd>`n<list>`n<param name=`"BD`">Synthetic</param>`n</list>`n</cmd>`n</rx>" 'AppCommand' 'GetRenameSource'
$renameParameter = try { ([xml]$renameXml).rx.cmd.list.param.name } catch { 'not XML' }
Assert-True ($renameParameter -eq 'BD' -and -not $renameXml.Contains('Synthetic')) "a name answer stays valid XML: $renameXml"

# A given name may equal an element name, an attribute name, a JSON key or a
# number: the answers must still parse to the same elements, keys and numbers.
function Get-XmlShape([string]$Text) {
    $document = [xml]$Text
    $elements = @($document.SelectNodes('//*') | ForEach-Object { $_.Name + '(' + (@($_.Attributes | ForEach-Object { $_.Name }) -join ',') + ')=' + $_.InnerText })
    return $elements -join ' '
}
function Get-JsonShape($Value, [string]$Path = '$') {
    if ($Value -is [System.Management.Automation.PSCustomObject]) {
        foreach ($property in $Value.PSObject.Properties) { Get-JsonShape $property.Value "$Path.$($property.Name)" }
        return
    }
    if ($Value -is [array]) {
        for ($index = 0; $index -lt $Value.Count; $index++) { Get-JsonShape $Value[$index] "$Path[$index]" }
        return
    }
    if ($Value -is [string]) { return "$Path=string" }
    return "$Path=$Value"
}
$collisionNames = '<SourceRename><Source index="1"><Default>CBL/SAT</Default><Rename>Volume</Rename></Source><Source index="2"><Default>DVD</Default><Rename>name</Rename></Source><Source index="3"><Default>CD</Default><Rename>0</Rename></Source><Source index="4"><Default>AUX1</Default><Rename>display</Rename></Source></SourceRename>'
$collisionAudio = '<Volume display="3"><Volume>Volume</Volume><Limit value="Volume">0</Limit><name>3</name><Level>-10.5</Level></Volume>'
$collisionHeos = '{"heos": {"command": "browse/get_music_sources", "result": "success", "message": ""}, "payload": [{"name": "Volume", "sid": 0, "Volume": 0, "duration": 123456789012}]}'
$collisionDirac = '{"slots": [{"name": "x", "index": 0, "display": [0, 1.5]}]}'
$collisions = @(
    [ordered]@{ part = 'inputs'; request = '3'; answer = $collisionNames },
    [ordered]@{ part = 'audio'; request = '9'; answer = $collisionAudio },
    [ordered]@{ part = 'heos'; request = 'browse/get_music_sources'; answer = $collisionHeos },
    [ordered]@{ part = 'dirac'; request = '/api/list-slots'; answer = $collisionDirac },
    [ordered]@{ part = 'telnet'; request = 'PSCEN ?'; lines = @('PSCEN 0', 'SSINFINA Volume') }
)
$collisionOut = Protect-Entries $collisions ''
$audioOut = $collisionOut[1].answer
$audioShape = try { Get-XmlShape $audioOut } catch { "not XML: $audioOut" }
$audioExpected = (Get-XmlShape $collisionAudio).Replace('=Volume', "=$Redacted")
Assert-True ($audioShape -eq $audioExpected) "a name equal to an element or attribute name leaves the elements whole: $audioShape"
Assert-True ($audioOut.Contains("value=`"$Redacted`"")) "a name in an attribute value is redacted: $audioOut"
$heosShape = try { (Get-JsonShape ($collisionOut[2].answer | ConvertFrom-Json)) -join ' ' } catch { "not JSON: $($collisionOut[2].answer)" }
Assert-True ($heosShape -eq ((Get-JsonShape ($collisionHeos | ConvertFrom-Json)) -join ' ')) "a name equal to a JSON key or a number leaves keys and numbers: $heosShape"
Assert-True ($collisionOut[2].answer.Contains("`"name`": `"$Redacted`"")) "a name in a JSON string is redacted: $($collisionOut[2].answer)"
$diracShape = try { (Get-JsonShape ($collisionOut[3].answer | ConvertFrom-Json)) -join ' ' } catch { "not JSON: $($collisionOut[3].answer)" }
Assert-True ($diracShape -eq ((Get-JsonShape ($collisionDirac | ConvertFrom-Json)) -join ' ')) "Dirac keys and numbers stay: $diracShape"
Assert-True (($collisionOut[4].lines -join '|') -eq "PSCEN 0|SSINFINA $Redacted") "a name that is a number leaves Telnet numbers: $($collisionOut[4].lines -join '|')"

# Only the text inside a name element goes: an empty one before a full one, and
# the elements nested in a name, stay in the tree.
$nameTrees = [ordered]@{
    'an empty name before a full one' = '<Info><Name/><Name display="1"/><Volume>3</Volume><Name display="2">Synthetic Deck</Name><Level>-10.5</Level></Info>'
    'names nested in a name'          = "<Network><MacAddress>`n<Ethernet>0A1B2C3D4E5F</Ethernet><WiFi>0A1B2C3D4E60</WiFi></MacAddress><FriendlyName display=`"3`"><DefaultName>Synthetic Default</DefaultName><CurrentName>Synthetic Lounge</CurrentName></FriendlyName><Dhcp>1</Dhcp></Network>"
    'a name as character data'        = '<Network><SSID><![CDATA[Synthetic <Net>]]></SSID><Dhcp>1</Dhcp></Network>'
}
foreach ($name in $nameTrees.Keys) {
    $treeOut = Protect-One $nameTrees[$name]
    $treeShape = try { Get-XmlShape $treeOut } catch { "not XML: $treeOut" }
    $treeExpected = Get-XmlShape ($nameTrees[$name] -replace '<!\[CDATA\[.*?\]\]>|Synthetic \w+|0A1B2C3D4E\w\w', $Redacted)
    Assert-True ($treeShape -ceq $treeExpected) "$name leaves the elements whole: $treeShape"
}

# The source rename page comes first, so that a stopped scan has already
# learnt the given names before other pages repeat them.
Assert-True ($OldWebControlAreas[0] -eq 'inputs') "the older Web Control reads the inputs first: $($OldWebControlAreas -join ',')"
Assert-True (@($NewWebControlPages.Keys)[0] -eq 'inputs') "the newer Web Control reads the inputs first: $(@($NewWebControlPages.Keys) -join ',')"

$hostOut = Protect-One '<Err>receiver.example:8080 refused</Err>' 'http' '/x' 'receiver.example'
Assert-True (-not $hostOut.Contains('receiver.example')) "the address given is redacted: $hostOut"

# -- JSON ------------------------------------------------------------------------------

$json = ConvertTo-JsonText ([ordered]@{ text = "a `"quoted`" <xml> line`r`nwith`ttab and " + [char]1 + ' and ' + [char]0xFC; list = @(1, 2.5, $true, $null, @()); nested = [ordered]@{ deeper = [ordered]@{ deepest = @('x') } } })
Assert-True (Test-ValidJson $json) "the writer's JSON is valid: $json"
Assert-True ($json.Contains('<xml>')) "angle brackets stay readable: $json"
Assert-True ($json.Contains('"deepest": ["x"]')) "deep nesting is kept: $json"

# The notes a scan keeps about itself, why it stopped and what the Web Control
# did, are shared with the file: they get the same redaction as the answers.
$noteReport = New-Report
$noteReport.entries.Add([ordered]@{ part = 'telnet'; request = 'NSFRN ?'; lines = @('NSFRN Synthetic Lounge') })
$noteReport.stopped = 'Synthetic Lounge at 192.168.7.21 closed the connection.'
$noteReport.web_control = [ordered]@{ generation = 'old'; stopped = 'Synthetic Lounge did not answer'; areas = [ordered]@{ audio = [ordered]@{ problem = 'no menu script at 192.168.7.21'; read = @(2, 14); left_out = @() } } }
$notePath = Join-Path ([IO.Path]::GetTempPath()) ("denon_scan_test_{0}.json" -f [guid]::NewGuid())
Save-Report $noteReport @{ Path = $notePath; Written = $null; Refused = $false } ''
$noteText = [IO.File]::ReadAllText($notePath)
Remove-Item -LiteralPath $notePath
Assert-True (-not $noteText.Contains('Synthetic') -and -not $noteText.Contains('192.168')) "why a scan stopped is redacted too: $noteText"
Assert-True ((Test-ValidJson $noteText) -and $noteText.Contains("`"stopped`": `"$Redacted did not answer`", `"areas`": {`"audio`": {`"problem`": `"no menu script at $Redacted`", `"read`": [2, 14], `"left_out`": []}}")) "the Web Control notes keep their structure: $noteText"

# -- whole scans against a fake receiver ------------------------------------------------

# A fake receiver in its own runspace: Telnet answers from a table, HTTP
# from a table by method and path, every request is recorded.
$FakeReceiver = {
    param($Telnet, $Http, $Received, $Stop, $ChangeAfter)
    $listeners = @{}
    $listeners['telnet'] = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
    foreach ($port in $Http.Keys) { $listeners["http$port"] = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0) }
    foreach ($listener in $listeners.Values) { $listener.Start() }
    # Published whole: the test starts its scan the moment the key appears.
    $ports = @{}
    foreach ($name in $listeners.Keys) { $ports[$name] = $listeners[$name].LocalEndpoint.Port }
    $Received['ports'] = $ports
    $telnetClients = New-Object System.Collections.Generic.List[object]
    $asked = 0
    while (-not $Stop.Value) {
        if ($listeners['telnet'].Pending()) { $telnetClients.Add(@{ Client = $listeners['telnet'].AcceptTcpClient(); Buffer = '' }) }
        foreach ($connection in $telnetClients.ToArray()) {
            $client = $connection.Client
            if ($client.Available -le 0) { continue }
            $bytes = New-Object byte[] $client.Available
            [void]$client.GetStream().Read($bytes, 0, $bytes.Length)
            $connection.Buffer += [Text.Encoding]::ASCII.GetString($bytes)
            while ($connection.Buffer.Contains("`r")) {
                $at = $connection.Buffer.IndexOf("`r")
                $line = $connection.Buffer.Substring(0, $at)
                $connection.Buffer = $connection.Buffer.Substring($at + 1)
                [void]$Received['telnet'].Add($line)
                $asked++
                $answer = @($Telnet[$line])
                if ($ChangeAfter -gt 0 -and $asked -eq $ChangeAfter) { $answer += 'MV30' }
                $text = (@($answer | Where-Object { $_ }) | ForEach-Object { "$_`r" }) -join ''
                if ($text) { $data = [Text.Encoding]::UTF8.GetBytes($text); $client.GetStream().Write($data, 0, $data.Length) }
            }
        }
        foreach ($port in $Http.Keys) {
            $listener = $listeners["http$port"]
            if (-not $listener.Pending()) { continue }
            $client = $listener.AcceptTcpClient()
            $stream = $client.GetStream()
            $reader = New-Object System.IO.StreamReader $stream, ([Text.Encoding]::ASCII)
            $request = $reader.ReadLine()
            $length = 0
            while (($header = $reader.ReadLine())) { if ($header -match '^Content-Length:\s*(\d+)') { $length = [int]$Matches[1] } }
            $body = New-Object char[] $length
            if ($length) { [void]$reader.ReadBlock($body, 0, $length) }
            $method, $path, $version = $request -split ' '
            [void]$Received['http'].Add("$port $method $path $(-join $body)")
            $key = "$method $path"
            $answer = if ($Http[$port].ContainsKey($key)) { $Http[$port][$key] } else { @(404, '') }
            $content = [Text.Encoding]::UTF8.GetBytes([string]$answer[1])
            $head = [Text.Encoding]::ASCII.GetBytes("HTTP/1.1 $($answer[0]) X`r`nContent-Length: $($content.Length)`r`nConnection: close`r`n`r`n")
            $stream.Write($head, 0, $head.Length)
            $stream.Write($content, 0, $content.Length)
            $client.Close()
        }
        Start-Sleep -Milliseconds 2
    }
    foreach ($connection in $telnetClients) { $connection.Client.Close() }
    foreach ($listener in $listeners.Values) { $listener.Stop() }
}

# Services the fake is given no pages for answer 404 at once. Windows takes two
# seconds to refuse a connection, so only a scan that asks for closed ports
# pays for them.
$HttpServicePorts = @(8080, 60006, 8090, 11080, 10443)

function Invoke-FakeScan([hashtable]$Telnet, [hashtable]$Http, [int]$ChangeAfter = 0,
    [string]$Path = (Join-Path ([IO.Path]::GetTempPath()) ("denon_scan_test_{0}.json" -f [guid]::NewGuid())),
    [switch]$OtherPortsClosed) {
    if (-not $OtherPortsClosed) {
        $Http = $Http.Clone()
        foreach ($port in $HttpServicePorts) { if (-not $Http.ContainsKey($port)) { $Http[$port] = @{} } }
    }
    $received = [hashtable]::Synchronized(@{ telnet = [System.Collections.ArrayList]::Synchronized((New-Object System.Collections.ArrayList)); http = [System.Collections.ArrayList]::Synchronized((New-Object System.Collections.ArrayList)) })
    $stop = [ref]$false
    $shell = [PowerShell]::Create()
    [void]$shell.AddScript($FakeReceiver).AddArgument($Telnet).AddArgument($Http).AddArgument($received).AddArgument($stop).AddArgument($ChangeAfter)
    $running = $shell.BeginInvoke()
    while (-not $received.ContainsKey('ports')) { Start-Sleep -Milliseconds 20 }
    $ports = $received['ports']
    # Ports the fake does not serve stay closed.
    $closed = { param($name) if ($ports.ContainsKey($name)) { $ports[$name] } else { 9 } }
    $script:TelnetPort = $ports['telnet']
    $script:HttpPort = & $closed 'http8080'
    $script:UpnpPort = & $closed 'http60006'
    $script:DiracPort = & $closed 'http8090'
    $script:WebControlPort = & $closed 'http11080'
    $script:OldWebControlPort = & $closed 'http10443'
    $script:HeosPort = 9
    try {
        $report = Invoke-Scan '127.0.0.1' $path 6>$null
        $text = [IO.File]::ReadAllText($path)
    } finally {
        $stop.Value = $true
        [void]$shell.EndInvoke($running)
        $fakeErrors = @($shell.Streams.Error | Select-Object -First 1 | ForEach-Object { "$_ at $($_.InvocationInfo.ScriptLineNumber): $($_.InvocationInfo.Line.Trim())" })
        Assert-True ($fakeErrors.Count -eq 0) "the fake receiver ran without errors: $($fakeErrors -join '; ')"
        $shell.Dispose()
        Remove-Item -LiteralPath $path -ErrorAction SilentlyContinue
    }
    # An answer no query fetches would leave its check without anything to check.
    $unasked = @($Telnet.Keys | Where-Object { @($received['telnet']) -notcontains $_ })
    Assert-True ($report.stopped -or $unasked.Count -eq 0) "every answer of the fake is asked for: $($unasked -join ', ')"
    # Web Control ports are mapped back to their real numbers for the checks.
    $requests = @($received['http'] | ForEach-Object {
            $_ -replace "^$($ports['http11080']) ", '11080 ' -replace "^$($ports['http10443']) ", '10443 ' -replace "^$($ports['http8080']) ", '8080 '
        })
    return @{ Report = $report; Text = $text; Telnet = @($received['telnet']); Http = $requests }
}

# Fast timing for the fakes; the receiver's own is kept for the tests in real time.
$receiverQuietMs = $TelnetQuietMs
$receiverSilentMs = $TelnetSilentMs
$TelnetQuietMs = 30
$TelnetSilentMs = 60
$TelnetGapMs = 0
$OldPagePauseMs = 0
$NewPagePauseMs = 0
$OldWebControlScheme = 'http'

$telnetAnswers = @{ 'PW?' = 'PWON'; 'ZM?' = 'ZMON'; 'SI?' = 'SIMPLAY'; 'MV?' = @('MV44', 'MVMAX 98'); 'MU?' = 'MUOFF'; 'Z2?' = @('Z2OFF', 'Z2MPLAY'); 'NSFRN ?' = 'NSFRN Synthetic Lounge'; 'SSFUN ?' = @('SSFUNBD Synthetic Deck', 'SSFUNTV TV Audio') }
$audioHtml = '<script src="../GlobalsServerInterface.js"></script><script src="AudioServerInterface.js"></script>'
$audioScript = 'x={CONFIG_SETUPMENU:"1",CONFIG_CENTERLEVELADJUST:"2",CONFIG_SUBWOOFERLEVELADJUST:"3",CONFIG_DIRACLIVE:"14"}'
$globalsScript = 'g={CONFIG_FRIENDLYNAME:"3",CONFIG_CENTERLEVELADJUST:"5"}'
$audioMenu = '<listSetupMenu><CenterLevelAdjust>3</CenterLevelAdjust><SubwooferLevelAdjust gray="1">1</SubwooferLevelAdjust><DiracLive>2</DiracLive></listSetupMenu>'
$oldWeb = @{ 'GET /ajax/globals/get_config?type=4' = @(200, '<ZonePower/>'); 'GET /audio/audio.html' = @(200, $audioHtml); 'GET /audio/AudioServerInterface.js' = @(200, $audioScript); 'GET /GlobalsServerInterface.js' = @(200, $globalsScript); 'GET /ajax/audio/get_config?type=1' = @(200, $audioMenu) }
foreach ($type in 2, 14) { $oldWeb["GET /ajax/audio/get_config?type=$type"] = @(200, "<Page$type/>") }
foreach ($type in $OldGlobalsPages) { $oldWeb["GET /ajax/globals/get_config?type=$type"] = @(200, "<Globals$type/>") }
$oldWeb['GET /ajax/globals/get_config?type=3'] = @(200, '<FriendlyName>Synthetic Lounge</FriendlyName>')
$port8080 = @{ 'GET /goform/Deviceinfo.xml' = @(200, '<Device_Info><ModelName>AVR-X9999H</ModelName><MacAddress>0A1B2C3D4E5F</MacAddress></Device_Info>'); 'POST /goform/AppCommand.xml' = @(200, '<rx><cmd><zone1>ON</zone1></cmd></rx>') }

$old = Invoke-FakeScan $telnetAnswers @{ 8080 = $port8080; 10443 = $oldWeb } -OtherPortsClosed
Assert-True (Test-ValidJson $old.Text) 'an older receiver gives a valid file'
Assert-True ($null -eq $old.Report.stopped) "an older receiver is scanned to the end: $($old.Report.stopped)"
Assert-True ($old.Report.web_control.generation -eq 'old') "the older Web Control is found: $($old.Report.web_control.generation)"
$pages = @($old.Http | Where-Object { $_ -like '10443 GET /ajax/*' } | ForEach-Object { ($_ -split ' ')[2] -replace '/get_config\?type=', ' ' -replace '^/ajax/', '' })
Assert-True (($pages -join ',') -eq 'globals 4,audio 1,audio 2,audio 14,globals 2,globals 3,globals 4,globals 5,globals 6,globals 7') "only offered pages, by the area's own numbers: $($pages -join ',')"
Assert-True (@($old.Http | Where-Object { $_ -like '*GlobalsServerInterface*' }).Count -eq 0) 'the shared script is not read'
foreach ($line in $old.Telnet) {
    Assert-True (-not (Test-Throws { Assert-ReadOnlyQuery $line })) "only queries go out over Telnet: '$line'"
}
Assert-True ($old.Telnet.Count -eq $TelnetQueries.Count + 2 * $StateQueries.Count) "every query is asked once: $($old.Telnet.Count)"
$methods = @($old.Http | ForEach-Object { ($_ -split ' ')[1] + ' ' + ($_ -split ' ')[2] } | Where-Object { $_ -notlike 'GET *' })
Assert-True (@($methods | Where-Object { $_ -notmatch '^POST /(goform/AppCommand(0300)?\.xml|ACT/control)$' }).Count -eq 0) "only the app commands are posted: $($methods -join ', ')"
$posted = @($old.Http | Where-Object { $_ -like '* POST *' }) -join ' '
Assert-True ($old.Report.functions['Zone 2'] -eq 'yes' -and $old.Report.functions['Dirac Live'] -eq 'no answer') 'the file says which functions the receiver has'
Assert-True (@($old.Report.unknown.telnet).Count -eq 0 -and $old.Text.IndexOf('"unknown"') -lt $old.Text.IndexOf('"entries"')) 'the file lists what is unknown before the answers'
Assert-True ($posted -notmatch 'Lock|QuickSelect') 'no lock or quick select is asked'
foreach ($secret in @('Synthetic', '0A1B2C3D4E5F', '127.0.0.1')) {
    Assert-True (-not $old.Text.Contains($secret)) "'$secret' is not in the file"
}
Assert-True ($old.Text.Contains('AVR-X9999H') -and $old.Text.Contains('SSFUNTV')) 'the model and the source codes are in the file'
Assert-True ($old.Text.Contains('"part": "heos"')) 'a receiver without HEOS is noted, not a stop'
Assert-True ([regex]::Matches($old.Text, '"status": "no answer"').Count -ge 3) 'services behind closed ports are noted, not a stop'

# The scan above asked every query; the others need the answered ones and
# enough more to notice a stop in between.
$TelnetQueries = @($TelnetQueries | Select-Object -First 40) + @('SSFUN ?', 'NSFRN ?', 'Z2NAME ?', 'Z3NAME ?',
    'PCDLS ?', 'SSINFINA ?')
$newWeb = @{ 'GET /ajax/globals/get_config?type=4' = @(200, '<ZonePower/>') }
$newScan = Invoke-FakeScan $telnetAnswers @{ 11080 = $newWeb }
$newPages = @($newScan.Http | Where-Object { $_ -like '11080 GET /ajax/*' }).Count
$expected = 1 + (@($NewWebControlPages.Values | ForEach-Object { $_ }) | Measure-Object).Count
Assert-True ($newScan.Report.web_control.generation -eq 'new' -and $newPages -eq $expected) "a newer receiver gets its page list, unknown pages answered 404 go on: $newPages of $expected"
Assert-True ($null -eq $newScan.Report.stopped) "a newer receiver with nothing on 8080 is scanned to the end: $($newScan.Report.stopped)"

# Every checkpoint is a file someone may share: none may hold a given name,
# even when the rename page failed and no other page taught it.
$script:Checkpoints = New-Object System.Collections.Generic.List[string]
$protectEntries = ${function:Protect-Entries}
function Protect-Entries {
    $protected = & $protectEntries @args
    $script:Checkpoints.Add((ConvertTo-JsonText $protected))
    return , $protected
}
$refusedRenameWeb = @{
    'GET /ajax/globals/get_config?type=4' = @(200, '<ZonePower/>')
    'GET /ajax/inputs/get_config?type=3'  = @(500, '')
    'GET /ajax/video/get_config?type=3'   = @(200, '<HDMISetup><PassThroughSource display="2"><Source>7</Source><List><HDMI1>Synthetic Box</HDMI1></List></PassThroughSource></HDMISetup>')
}
$refusedRename8080 = @{ 'GET /goform/Deviceinfo.xml' = @(200, '<Device_Info><Shortcut><Category>4</Category><DispName>Synthetic Box</DispName><FuncName>CBL/SAT</FuncName></Shortcut></Device_Info>') }
$refusedRename = Invoke-FakeScan $telnetAnswers @{ 8080 = $refusedRename8080; 11080 = $refusedRenameWeb }
Assert-True ($script:Checkpoints.Count -ge 5) "a checkpoint follows every stage: $($script:Checkpoints.Count)"
Assert-True (@($script:Checkpoints | Where-Object { $_.Contains('Synthetic') }).Count -eq 0) "no checkpoint holds a name the failed rename page would have taught: $(@($script:Checkpoints | Where-Object { $_.Contains('Synthetic') }) | Select-Object -First 1)"
Assert-True (-not $refusedRename.Text.Contains('Synthetic')) "the file of a scan whose rename page failed holds no given name"
# A Dirac slot name in the window of another query, copied later in Telnet and
# on a setup page; the Dirac page itself does not answer.
$script:Checkpoints.Clear()
$diracTelnet = $telnetAnswers.Clone()
$diracTelnet['MS?'] = @('MSSTEREO', "OPDLSSL1NAME Qzv7Filter$padding", 'OPDLSSL1TYP ART')
$diracTelnet['PCDLS ?'] = "PCDLSSL1NAMESP1 Qzv7Filter$padding"
$diracTelnet['SSINFINA ?'] = 'SSINFINA Qzv7Filter'
$diracWeb = @{ 'GET /ajax/globals/get_config?type=4' = @(200, '<ZonePower/>'); 'GET /ajax/audio/get_config?type=1' = @(200, '<Info><Text>Qzv7Filter</Text></Info>') }
$diracScan = Invoke-FakeScan $diracTelnet @{ 11080 = $diracWeb }
${function:Protect-Entries} = $protectEntries
Assert-True ($script:Checkpoints.Count -ge 5 -and @($script:Checkpoints | Where-Object { $_.Contains('Qzv7') }).Count -eq 0) "no checkpoint holds a Dirac slot name: $(@($script:Checkpoints | Where-Object { $_.Contains('Qzv7') }) | Select-Object -First 1)"
Assert-True (-not $diracScan.Text.Contains('Qzv7') -and $diracScan.Text.Contains("OPDLSSL1NAME $Redacted")) "the file of a scan holds no Dirac slot name"

$standby = Invoke-FakeScan @{ 'PW?' = 'PWSTANDBY'; 'ZM?' = 'ZMOFF' } @{}
Assert-True ($standby.Report.standby -and $standby.Text.Contains('"standby": true')) 'a receiver in standby is noted'
Assert-True ($standby.Report.web_control.generation -eq 'none') 'no Web Control, no pages'

$changed = Invoke-FakeScan $telnetAnswers @{} 20
Assert-True ($changed.Report.functions['Zone 2'] -eq 'yes' -and $changed.Report.functions['Trigger output'] -eq 'not asked') 'a stopped scan tells what it did not ask'
$summaryText = @(Get-SummaryText $changed.Report) -join " "
Assert-True ($summaryText -like '*not asked*') "the console says so, too: $summaryText"
Assert-True ([string]$changed.Report.stopped -like 'receiver changed: MV30') "operating the receiver stops the scan: $($changed.Report.stopped)"
Assert-True ((Test-ValidJson $changed.Text) -and $changed.Text.Contains('receiver changed')) 'a stopped scan still saves its file'
Assert-True ($changed.Telnet.Count -lt 30) "nothing is asked after the stop: $($changed.Telnet.Count)"

# An existing file is never replaced, and a scan that never reached the
# receiver writes nothing.
$existing = Join-Path ([IO.Path]::GetTempPath()) ("denon_scan_test_{0}.json" -f [guid]::NewGuid())
[IO.File]::WriteAllText($existing, 'earlier capture')
$script:TelnetPort = 9
$refusedExisting = Invoke-Scan '127.0.0.1' $existing 6>$null
Assert-True ([IO.File]::ReadAllText($existing) -eq 'earlier capture') 'an earlier capture is not overwritten'
Assert-True ([string]$refusedExisting.stopped -like '*exists*') "a scan to an existing file says so: $($refusedExisting.stopped)"
Remove-Item -LiteralPath $existing
$refusedPath = Join-Path ([IO.Path]::GetTempPath()) ("denon_scan_test_{0}.json" -f [guid]::NewGuid())
[void](Invoke-Scan '127.0.0.1' $refusedPath 6>$null)
Assert-True (-not (Test-Path -LiteralPath $refusedPath)) 'a scan without a Telnet connection writes no file'
Assert-True (@(Get-ChildItem -LiteralPath ([IO.Path]::GetTempPath()) -Filter ([IO.Path]::GetFileName($refusedPath) + '*')).Count -eq 0) 'no temporary file is left behind'

# Two scans that chose the same name: the other one may write it before this
# one's first save or replace it later. Its file stays; this scan stops.
$foreignPath = Join-Path ([IO.Path]::GetTempPath()) ("denon_scan_test_{0}.json" -f [guid]::NewGuid())
$saveReport = ${function:Save-Report}
function Save-Report {
    $script:Saves++
    if ($script:Saves -eq $script:ForeignAtSave) { [IO.File]::WriteAllText($foreignPath, 'other capture') }
    & $saveReport @args
}
foreach ($foreignAtSave in 1, 2) {
    $script:Saves = 0
    $script:ForeignAtSave = $foreignAtSave
    $raced = Invoke-FakeScan $telnetAnswers @{} 0 $foreignPath
    $racedStart = $raced.Text.Substring(0, [math]::Min(40, $raced.Text.Length))
    Assert-True ($raced.Text -eq 'other capture') "another scan's file written before save $foreignAtSave stays: $racedStart"
    Assert-True ([string]$raced.Report.stopped -like "*$foreignPath*") "a scan that lost its file name says so: $($raced.Report.stopped)"
}
${function:Save-Report} = $saveReport
Assert-True (@(Get-ChildItem -LiteralPath ([IO.Path]::GetTempPath()) -Filter ([IO.Path]::GetFileName($foreignPath) + '*')).Count -eq 0) 'a scan that lost its file name leaves no temporary file'

# A system error about the file names its full path, and with it the account of
# whoever scans: the path must not reach the file.
$publishReport = ${function:Publish-Report}
$script:Publishes = 0
function Publish-Report {
    $script:Publishes++
    if ($script:Publishes -eq 2) { throw [IO.IOException]::new("The process cannot access the file 'D:\Scans of SyntheticAccount\scan.json'.") }
    & $publishReport @args
}
$lockedOnce = Invoke-FakeScan $telnetAnswers @{}
${function:Publish-Report} = $publishReport
Assert-True (-not $lockedOnce.Text.Contains('SyntheticAccount') -and -not ([string]$lockedOnce.Report.stopped).Contains('SyntheticAccount')) "a file error leaves the path out of the file: $($lockedOnce.Report.stopped)"
Assert-True ([string]$lockedOnce.Report.stopped -and $lockedOnce.Text.Contains('"stopped": "')) "a file error is noted as the reason to stop: $($lockedOnce.Report.stopped)"

# A receiver that never stops talking still ends each read.
$TelnetQuietMs = $receiverQuietMs
$TelnetSilentMs = $receiverSilentMs
$chatty = Invoke-Command {
    $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $script:TelnetPort = $listener.LocalEndpoint.Port
    try {
        $telnet = Open-Telnet '127.0.0.1'
        $server = $listener.AcceptTcpClient()
        $talk = [PowerShell]::Create()
        [void]$talk.AddScript({
                param($Client)
                $stream = $Client.GetStream()
                try { for ($index = 0; $index -lt 200; $index++) { $line = [Text.Encoding]::ASCII.GetBytes("PSTALK $index`r"); $stream.Write($line, 0, $line.Length); Start-Sleep -Milliseconds 100 } } catch { }
            }).AddArgument($server)
        $running = $talk.BeginInvoke()
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $lines = Read-TelnetLines $telnet $TelnetQuietMs $TelnetSilentMs
        $took = $clock.ElapsedMilliseconds
        $server.Close(); $telnet.Client.Close()
        [void]$talk.EndInvoke($running); $talk.Dispose()
        @{ Took = $took; Count = $lines.Count }
    } finally { $listener.Stop() }
}
$readLimit = if (Get-Variable TelnetMaxMs -ErrorAction SilentlyContinue) { $TelnetMaxMs } else { 0 }
Assert-True ($readLimit -gt 0 -and $chatty.Took -lt ($readLimit + 1000) -and $chatty.Count -gt 0) "a read ends while the receiver keeps talking: $($chatty.Took) ms, $($chatty.Count) lines"

# A long list pauses in the middle: up to 0.52 s on an AVC-X3800H.
$paused = Invoke-Command {
    $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $script:TelnetPort = $listener.LocalEndpoint.Port
    try {
        $telnet = Open-Telnet '127.0.0.1'
        $server = $listener.AcceptTcpClient()
        $talk = [PowerShell]::Create()
        [void]$talk.AddScript({
                param($Client)
                $stream = $Client.GetStream()
                foreach ($line in "PSFIRST`r", "PSLAST`r") {
                    $bytes = [Text.Encoding]::ASCII.GetBytes($line)
                    $stream.Write($bytes, 0, $bytes.Length)
                    Start-Sleep -Milliseconds 520
                }
            }).AddArgument($server)
        $running = $talk.BeginInvoke()
        $lines = Read-TelnetLines $telnet $TelnetQuietMs $TelnetSilentMs
        [void]$talk.EndInvoke($running); $talk.Dispose()
        $server.Close(); $telnet.Client.Close()
        , $lines
    } finally { $listener.Stop() }
}
Assert-True (($paused -join ',') -eq 'PSFIRST,PSLAST') "a list that pauses in the middle stays one answer: $($paused -join ',')"

# A receiver that sends without a pause, with or without line ends, still
# ends each read on time and with bounded text. The sender stops on its own
# after a hard limit, so a broken read cannot hang the tests.
$ContinuousSender = {
    param($Client, [string]$Payload, [int]$LimitMs)
    $stream = $Client.GetStream()
    $block = [Text.Encoding]::ASCII.GetBytes($Payload)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    try { while ($clock.ElapsedMilliseconds -lt $LimitMs) { $stream.Write($block, 0, $block.Length) } } catch { }
}
function Measure-ContinuousRead([string]$Payload) {
    $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $script:TelnetPort = $listener.LocalEndpoint.Port
    try {
        $telnet = Open-Telnet '127.0.0.1'
        $server = $listener.AcceptTcpClient()
        $sender = [PowerShell]::Create()
        [void]$sender.AddScript($ContinuousSender).AddArgument($server).AddArgument($Payload).AddArgument($TelnetMaxMs + 6000)
        $running = $sender.BeginInvoke()
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $lines = Read-TelnetLines $telnet $TelnetQuietMs $TelnetSilentMs
        $took = $clock.ElapsedMilliseconds
        $pending = $telnet.Pending.Length
        $server.Close(); $telnet.Client.Close()
        [void]$sender.EndInvoke($running); $sender.Dispose()
        $longest = ($lines | ForEach-Object { $_.Length } | Measure-Object -Maximum).Maximum
        return @{ Took = $took; Count = $lines.Count; Longest = [int]$longest; Pending = $pending }
    } finally { $listener.Stop() }
}
$lineLimit = if (Get-Variable TelnetMaxLineLength -ErrorAction SilentlyContinue) { $TelnetMaxLineLength } else { 0 }
$talking = Measure-ContinuousRead ((0..999 | ForEach-Object { "PSTALK $_`r" }) -join '')
Assert-True ($talking.Took -lt ($TelnetMaxMs + 1000) -and $talking.Count -gt 0 -and $talking.Count -le $TelnetMaxLines) "a read ends while the receiver sends lines without a pause: $($talking.Took) ms, $($talking.Count) lines"
$endless = Measure-ContinuousRead ('X' * 65536)
Assert-True ($endless.Took -lt ($TelnetMaxMs + 1000)) "a read ends while the receiver sends without a line end: $($endless.Took) ms"
Assert-True ($lineLimit -gt 0 -and $endless.Pending -le $lineLimit -and $endless.Longest -le $lineLimit) "text without a line end stays bounded: $($endless.Pending) pending, longest line $($endless.Longest)"
# Lines left over when a read is cut belong to that read, not to the next query.
Assert-True ($talking.Pending -eq 0) "a cut read leaves no lines for the next query: $($talking.Pending) characters pending"

# HEOS that trickles one character at a time, or sends one endless line,
# still ends its answer on time.
$HeosSender = {
    param($Listener, [string]$Payload, [int]$PauseMs, [int]$LimitMs)
    $client = $Listener.AcceptTcpClient()
    $stream = $client.GetStream()
    $block = [Text.Encoding]::ASCII.GetBytes($Payload)
    $clock = [Diagnostics.Stopwatch]::StartNew()
    try {
        while ($clock.ElapsedMilliseconds -lt $LimitMs) {
            $stream.Write($block, 0, $block.Length)
            Start-Sleep -Milliseconds $PauseMs
        }
    } catch { }
    $client.Close()
}
function Measure-HeosRead([string]$Payload, [int]$PauseMs) {
    $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $script:HeosPort = $listener.LocalEndpoint.Port
    $sender = [PowerShell]::Create()
    [void]$sender.AddScript($HeosSender).AddArgument($listener).AddArgument($Payload).AddArgument($PauseMs).AddArgument(8000)
    $running = $sender.BeginInvoke()
    try {
        $report = New-Report
        $clock = [Diagnostics.Stopwatch]::StartNew()
        Read-HeosPart $report '127.0.0.1'
        $took = $clock.ElapsedMilliseconds
        [void]$sender.EndInvoke($running); $sender.Dispose()
        $stopped = @($report.entries | Where-Object { $_.request -eq 'stopped' })
        return @{ Took = $took; Stopped = $stopped.Count; Answers = @($report.entries | Where-Object { $_.status -eq 'ok' }).Count }
    } finally { $listener.Stop() }
}
$heosTimeout = $HeosTimeoutMs
$HeosTimeoutMs = 1500
$trickle = Measure-HeosRead '{' 200
Assert-True ($trickle.Took -lt ($HeosTimeoutMs + 1000) -and $trickle.Stopped -eq 1 -and $trickle.Answers -eq 0) "a HEOS answer that trickles in ends on time: $($trickle.Took) ms"
$HeosTimeoutMs = 20000
$HeosMaxLineBytes = 65536
$endlessHeos = Measure-HeosRead ('x' * 8192) 1
Assert-True ($endlessHeos.Took -lt 3000 -and $endlessHeos.Stopped -eq 1 -and $endlessHeos.Answers -eq 0) "a HEOS line without an end stops at its length limit: $($endlessHeos.Took) ms"
$HeosTimeoutMs = $heosTimeout

# A HEOS that first says the command is under way, then answers in pieces.
$heosListener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
$heosListener.Start()
$HeosPort = $heosListener.LocalEndpoint.Port
$heosAnswerer = [PowerShell]::Create()
[void]$heosAnswerer.AddScript({
        param($Listener)
        $client = $Listener.AcceptTcpClient()
        $stream = $client.GetStream()
        $reader = New-Object System.IO.StreamReader $stream, ([Text.Encoding]::ASCII)
        while ($null -ne ($request = $reader.ReadLine())) {
            $command = ($request -replace '^heos://', '') -replace '\?.*$', ''
            $answer = "{`"heos`": {`"command`": `"$command`", `"message`": `"command under process`"}}`r`n{`"heos`": {`"command`": `"$command`"}, `"payload`": [{`"pid`": 5}]}`r`n"
            $bytes = [Text.Encoding]::UTF8.GetBytes($answer)
            $stream.Write($bytes, 0, 20); Start-Sleep -Milliseconds 20; $stream.Write($bytes, 20, $bytes.Length - 20)
        }
        $client.Close()
    }).AddArgument($heosListener)
$heosRunning = $heosAnswerer.BeginInvoke()
$heosReport = New-Report
Read-HeosPart $heosReport '127.0.0.1'
[void]$heosAnswerer.EndInvoke($heosRunning); $heosAnswerer.Dispose(); $heosListener.Stop()
$heosAnswers = @($heosReport.entries | Where-Object { $_.status -eq 'ok' })
Assert-True ($heosAnswers.Count -eq 3 + $HeosPlayerCommands.Count -and @($heosAnswers | Where-Object { $_.answer -match 'under process' }).Count -eq 0) "HEOS answers are read past the progress line: $(@($heosReport.entries | ForEach-Object { "$($_.request)=$($_.status)" }) -join ', ')"

# Each progress line shows HEOS is still working: the time limit counts from
# the last one, so several of them together may take longer than the limit.
$heosTimeout = $HeosTimeoutMs
$HeosTimeoutMs = 1000
$heosListener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
$heosListener.Start()
$HeosPort = $heosListener.LocalEndpoint.Port
$heosAnswerer = [PowerShell]::Create()
[void]$heosAnswerer.AddScript({
        param($Listener)
        $client = $Listener.AcceptTcpClient()
        $stream = $client.GetStream()
        $reader = New-Object System.IO.StreamReader $stream, ([Text.Encoding]::ASCII)
        while ($null -ne ($request = $reader.ReadLine())) {
            $command = ($request -replace '^heos://', '') -replace '\?.*$', ''
            $progress = [Text.Encoding]::UTF8.GetBytes("{`"heos`": {`"command`": `"$command`", `"message`": `"command under process`"}}`r`n")
            foreach ($step in 1..3) { Start-Sleep -Milliseconds 400; $stream.Write($progress, 0, $progress.Length) }
            Start-Sleep -Milliseconds 400
            $answer = [Text.Encoding]::UTF8.GetBytes("{`"heos`": {`"command`": `"$command`"}, `"payload`": []}`r`n")
            $stream.Write($answer, 0, $answer.Length)
        }
        $client.Close()
    }).AddArgument($heosListener)
$heosRunning = $heosAnswerer.BeginInvoke()
$slowReport = New-Report
Read-HeosPart $slowReport '127.0.0.1'
[void]$heosAnswerer.EndInvoke($heosRunning); $heosAnswerer.Dispose(); $heosListener.Stop()
$HeosTimeoutMs = $heosTimeout
$slowAnswers = @($slowReport.entries | Where-Object { $_.status -eq 'ok' })
Assert-True ($slowAnswers.Count -eq 3) "HEOS answers after several progress lines are read: $(@($slowReport.entries | ForEach-Object { "$($_.request)=$($_.status)" }) -join ', ')"

# A silent query ends on the receiver's own timing.
$TelnetQuietMs = $receiverQuietMs
$TelnetSilentMs = $receiverSilentMs
$silent = Invoke-Command {
    $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
    $listener.Start()
    $script:TelnetPort = $listener.LocalEndpoint.Port
    try {
        $telnet = Open-Telnet '127.0.0.1'
        $server = $listener.AcceptTcpClient()
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $lines = Send-TelnetQuery $telnet 'PW?'
        $took = $clock.ElapsedMilliseconds
        $reply = [Text.Encoding]::ASCII.GetBytes("PSA`r`nPSB`rPSC`r")
        $server.GetStream().Write($reply, 0, $reply.Length)
        $more = Read-TelnetLines $telnet $TelnetQuietMs $TelnetSilentMs
        $server.Close(); $telnet.Client.Close()
        @{ Took = $took; Lines = $lines; More = $more }
    } finally { $listener.Stop() }
}
Assert-True ($silent.Lines.Count -eq 0 -and $silent.Took -ge 1500 -and $silent.Took -lt 2500) "a silent query ends after the silence limit: $($silent.Took) ms"
Assert-True (($silent.More -join ',') -eq 'PSA,PSB,PSC') "lines ending in CR or CR LF all arrive: $($silent.More -join ',')"

# -----------------------------------------------------------------------------------------

if ($script:Failures.Count) {
    $script:Failures | ForEach-Object { Write-Host "FAILED: $_" }
    Write-Host "$($script:Failures.Count) of $($script:Checks) checks failed"
    exit 1
}
Write-Host "all $($script:Checks) checks passed (PowerShell $($PSVersionTable.PSVersion))"
