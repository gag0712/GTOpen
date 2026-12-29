# Runs GTOpen's checks for AMD graphics cards on this PC and writes down how they went.
#
# In PowerShell, in the folder this file is in:
#
#   powershell -ExecutionPolicy Bypass -File .\run-on-card.ps1
#
# To work in another folder than GTOpen-amd-upstream in your user folder, name it:
#
#   powershell -ExecutionPolicy Bypass -File .\run-on-card.ps1 D:\GTOpen-amd-test
#
# It needs Git, Rust and AMD's newest graphics driver. It gets the code into that folder,
# which is a copy of its own: your GTOpen and your saves are not touched. Then it builds and
# runs one check after the other, also when one fails. At the end there is a table, and the
# logs are in the folder card-logs in there. Close GTOpen, games and videos before: they use
# the card too. The screen may stutter while it runs.

param(
    [string]$Folder = (Join-Path $HOME 'GTOpen-amd-upstream')
)

$Repository = 'https://github.com/gag0712/GTOpen.git'
$Branch = 'amd-cards-upstream'
# a step that takes longer than this hangs, and the next one gets its turn
$LongestMinutes = 60

$ErrorActionPreference = 'Continue'
$Folder = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Folder)
$Logs = Join-Path $Folder 'card-logs'
$Done = New-Object System.Collections.ArrayList

function Stop-Here([string]$Why) {
    Write-Host $Why -ForegroundColor Red
    exit 1
}

# The last line in a log that is still being written.
function Get-LastLine([string]$Log) {
    try {
        $file = [IO.File]::Open($Log, 'Open', 'Read', 'ReadWrite')
        try {
            $null = $file.Seek([Math]::Max(0, $file.Length - 2000), 'Begin')
            $bytes = New-Object byte[] 2000
            $count = $file.Read($bytes, 0, 2000)
        } finally { $file.Dispose() }
        $lines = [Text.Encoding]::UTF8.GetString($bytes, 0, $count) -split "`r?`n" | Where-Object { $_.Trim() }
        if ($lines) { return @($lines)[-1].Trim() }
    } catch { }
    return ' '
}

# Runs one command with all it says in a log. The exit code, or $null when it took too long.
# (cmd writes the log: Windows' own PowerShell takes what cargo says for errors.)
function Invoke-Logged([string]$Name, [string]$Command, [string]$Log, [string]$In) {
    $start = New-Object System.Diagnostics.ProcessStartInfo
    $start.FileName = 'cmd.exe'
    $start.Arguments = '/d /s /c "' + $Command + ' > "' + $Log + '" 2>&1"'
    $start.WorkingDirectory = $In
    $start.UseShellExecute = $false
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    $process = [System.Diagnostics.Process]::Start($start)
    $code = $null
    while ($true) {
        if ($process.WaitForExit(1000)) {
            $process.WaitForExit()
            $code = $process.ExitCode
            break
        }
        $minutes = $clock.Elapsed.TotalMinutes
        if ($minutes -gt $LongestMinutes) {
            Write-Host "      it has taken $LongestMinutes minutes: stopped"
            & taskkill.exe /PID $process.Id /T /F | Out-Null
            break
        }
        $last = Get-LastLine $Log
        Write-Progress -Activity "$Name, $([Math]::Floor($minutes)) min" -Status $last.Substring(0, [Math]::Min(100, $last.Length))
    }
    Write-Progress -Activity $Name -Completed
    return $code
}

# What a log says about the tests in it: their result lines, the check's RESULT, what failed.
function Read-Results([string]$Log) {
    $results = @(); $failed = @(); $names = @(); $listing = $false
    $lines = @()
    try { $lines = [IO.File]::ReadAllLines($Log, [Text.Encoding]::UTF8) } catch { }
    foreach ($line in $lines) {
        if ($line -match '^\s*RESULT: ') { $results += $line.Trim() }
        elseif ($line -match '^\s*FAIL  ') { $failed += $line.Trim() }
        elseif ($line -eq 'failures:') { $listing = $true; $names = @() }
        elseif ($line -match 'test result: ') {
            $results += $line.Substring($line.IndexOf('test result: ')).Trim()
            if ($listing) { $failed += $names }
            $listing = $false; $names = @()
        }
        elseif ($listing -and $line -match '^    (\S+)$') { $names += $Matches[1] }
    }
    return @{ Results = $results; Failed = $failed }
}

function Invoke-Step([string]$Name, [string]$Command) {
    $number = $Done.Count + 1
    $log = Join-Path $Logs ('{0:00}-{1}.log' -f $number, ($Name -replace '[^A-Za-z0-9_]+', '-').Trim('-'))
    Write-Host ('{0}  step {1} of {2}: {3}' -f (Get-Date -Format 'HH:mm'), $number, $Steps, $Name)
    $clock = [System.Diagnostics.Stopwatch]::StartNew()
    $code = Invoke-Logged $Name $Command $log $Folder
    $read = Read-Results $log
    $passed = ($code -eq 0) -and -not ($read.Results -match 'RESULT: FAIL')
    $results = $read.Results
    if ($null -eq $code) { $results += "stopped after $LongestMinutes minutes" }
    elseif (-not $passed -and -not $results) { $results += "ended with code $code and no result: the end of the log says more" }
    $null = $Done.Add(@{
        Name = $Name; Passed = $passed; Minutes = $clock.Elapsed.TotalMinutes
        Results = $results; Failed = $read.Failed; Log = Split-Path $log -Leaf
    })
    $color = 'Green'; $word = 'PASS'
    if (-not $passed) { $color = 'Red'; $word = 'FAIL' }
    Write-Host ('       {0}  {1:0.0} minutes' -f $word, $clock.Elapsed.TotalMinutes) -ForegroundColor $color
    return $passed
}

# ---- what has to be there

$cargo = Join-Path $HOME '.cargo\bin'
if (Test-Path $cargo) { $env:PATH = "$cargo;$env:PATH" }
if (-not (Get-Command git -ErrorAction SilentlyContinue)) { Stop-Here 'Git is not installed: https://git-scm.com/download/win' }
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { Stop-Here 'Rust is not installed: https://rustup.rs' }
if (-not (Test-Path "$env:SystemRoot\System32\amdhip64_[67].dll")) {
    Write-Host 'The AMD graphics driver was not found (amdhip64_7.dll). The check will say more.' -ForegroundColor Yellow
}
if (Get-Process gto-server -ErrorAction SilentlyContinue) {
    Write-Host 'GTOpen is running. Nothing happens to it, but it shares the card: if it solves now, stop it for right speeds.' -ForegroundColor Yellow
}
# Colors would only clutter the logs, and nothing set for another test should count here.
$env:CARGO_TERM_COLOR = 'never'
foreach ($name in 'SOLVER_GPU', 'SOLVER_GPU_MEM_MB', 'SOLVER_GPU_LEFT_GB', 'SOLVER_HIP', 'SOLVER_PIECES', 'SOLVER_STORAGE') {
    Remove-Item "Env:$name" -ErrorAction SilentlyContinue
}

# ---- the code

$log = Join-Path ([IO.Path]::GetTempPath()) 'gtopen-card-git.log'
if (Test-Path -LiteralPath $Folder) {
    Stop-Here "$Folder already exists. Choose a new folder: run-on-card.ps1 D:\GTOpen-amd-test"
} else {
    Write-Host "Getting $Branch into $Folder (about 150 MB)"
    $code = Invoke-Logged 'git clone' "git clone --depth 1 --config core.longpaths=true --branch $Branch $Repository `"$Folder`"" $log ([IO.Path]::GetTempPath())
}
if ($code -ne 0) {
    Get-Content $log -ErrorAction SilentlyContinue | Select-Object -Last 15 | Write-Host
    Stop-Here 'Git could not get the code: the lines above say why.'
}
$null = New-Item -ItemType Directory -Force -Path $Logs
if ((& git -C $Folder rev-parse HEAD) -ne '09a75d82b1edf96ea42f64ec4541f77d3d898520') {
    Stop-Here 'The branch changed since this test was prepared. Please check the revision.'
}

# ---- the steps

$solver = 'cargo test --release --locked -p solver --features rocm'
$one = '--test-threads=1 --nocapture'
$tests = @('hip', 'hip_apart', 'gpu', 'gpu_fit', 'gpu_rnr', 'first_pass', 'river_games', 'river_oracle', 'preflop_gpu', 'preflop_gpu_rnr') |
    Where-Object { Test-Path (Join-Path $Folder "crates/solver/tests/$_.rs") }
$models = Test-Path (Join-Path $Folder 'crates/solver/tests/multiway_profile.rs')
$named = ($tests | ForEach-Object { "--test $_" }) -join ' '
if ($models) { $named += ' --test multiway_profile' }

$todo = New-Object System.Collections.ArrayList
function Add-Step([string]$Name, [string]$Command) { $null = $todo.Add(@{ Name = $Name; Command = $Command }) }
Add-Step 'hip-check' 'cargo run --release --locked -p solver --features rocm --bin solve-cli -- hip-check'
foreach ($test in $tests) { Add-Step "test $test" "$solver --test $test -- $one" }
Add-Step 'lib gpu (two players)' "$solver --lib gpu:: -- --skip preflop::gpu $one"
Add-Step 'lib multiway (three players)' "$solver --lib multiway -- --ignored --skip write_the $one"
Add-Step 'lib preflop gpu (Preflop Lab)' "$solver --lib preflop::gpu -- $one"
Add-Step 'lib hip (the driver)' "$solver --lib hip:: -- --include-ignored $one"
Add-Step 'lib subgame (Solve further)' "$solver --lib subgame -- --ignored --skip time_ $one"
if ($models) { Add-Step 'test multiway_profile' "$solver --test multiway_profile -- --ignored $one" }
Add-Step 'server' 'cargo test --release --locked -p server --features rocm --no-fail-fast -- --test-threads=1'
$appCheck = Test-Path (Join-Path $Folder 'tools/app-check.mjs')
if ($appCheck -and (Get-Command node -ErrorAction SilentlyContinue)) { Add-Step 'app-check' 'node tools/app-check.mjs' }
$Steps = $todo.Count + 3

$whole = [System.Diagnostics.Stopwatch]::StartNew()
Write-Host "Logs: $Logs"
Write-Host 'The builds take some minutes each the first time.'
$built = Invoke-Step 'build the app' 'cargo build --release --locked -p server --features rocm'
if ($built) { $built = Invoke-Step 'build the card tests' "$solver --no-run --lib $named" }
if ($built) { $built = Invoke-Step 'build the server tests' 'cargo test --release --locked -p server --features rocm --no-run' }
if ($built) {
    foreach ($step in $todo) { $null = Invoke-Step $step.Name $step.Command }
}

# ---- the table

$table = New-Object System.Collections.ArrayList
function Say([string]$Line) { $null = $table.Add($Line) }
$bad = @($Done | Where-Object { -not $_.Passed }).Count
Say ('GTOpen on this card: {0} of {1} steps passed, in {2:0} minutes' -f ($Done.Count - $bad), $Done.Count, $whole.Elapsed.TotalMinutes)
if (-not $built) { Say 'A build failed, so the rest was left out. The end of its log says why.' }
Say ''
foreach ($step in $Done) {
    $word = 'PASS'; if (-not $step.Passed) { $word = 'FAIL' }
    Say ('{0}  {1,-32} {2,5:0.0} min   {3}' -f $word, $step.Name, $step.Minutes, $step.Log)
    foreach ($line in $step.Results) { Say "        $line" }
    foreach ($line in $step.Failed) { Say "        failed: $line" }
}
Say ''
$code = & git -C $Folder log -1 '--format=%h %cd %s' --date=short
Say "code: $Branch $code"
Say "rust: $(& cargo --version)"
try {
    Say "windows: $([Environment]::OSVersion.Version)"
    Get-CimInstance Win32_Processor -ErrorAction Stop | ForEach-Object { Say "processor: $($_.Name.Trim())" }
    Get-CimInstance Win32_VideoController -ErrorAction Stop | ForEach-Object { Say "graphics: $($_.Name), driver $($_.DriverVersion)" }
} catch { }
[IO.File]::WriteAllLines((Join-Path $Logs 'summary.txt'), [string[]]$table)

Write-Host ''
foreach ($line in $table) {
    if ($line -match '^FAIL|^\s+failed: ') { Write-Host $line -ForegroundColor Red } else { Write-Host $line }
}
Write-Host ''
Write-Host "Logs and this table (summary.txt): $Logs"
try {
    $zip = Join-Path $Folder 'card-logs.zip'
    Compress-Archive -Path (Join-Path $Logs '*') -DestinationPath $zip -Force -ErrorAction Stop
    Write-Host "All of it in one file: $zip"
} catch { }
if ($bad) { exit 1 }
