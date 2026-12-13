function New-TestProfileName {
    param(
        [Parameter(Mandatory = $true)][string]$Value,
        [ValidateRange(16, 48)][int]$MaxLength = 35
    )

    $name = [regex]::Replace($Value, '[^A-Za-z0-9_-]', '-')
    if ($name.Length -eq 0 -or $name[0] -notmatch '[A-Za-z0-9]') {
        throw "Test profile must start with an ASCII letter or digit: $Value"
    }
    if ($name.Length -le $MaxLength) { return $name }

    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $bytes = [System.Text.Encoding]::UTF8.GetBytes($Value)
        $hash = ([System.BitConverter]::ToString($sha.ComputeHash($bytes))).Replace('-', '').ToLowerInvariant()
    } finally {
        $sha.Dispose()
    }
    $suffix = '-' + $hash.Substring(0, 12)
    $prefix = $name.Substring(0, $MaxLength - $suffix.Length).TrimEnd('-', '_')
    return $prefix + $suffix
}
