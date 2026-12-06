# Build app/mojito.ico from the 1024 px source art. The icon carries several
# PNG-compressed sizes so Explorer, the taskbar and the tray pick a sharp one.
param(
    [string]$Source = (Join-Path $PSScriptRoot "..\docs\icon\mojito-appicon.png"),
    [string]$Destination = (Join-Path $PSScriptRoot "..\app\mojito.ico")
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing

$sourcePath = (Resolve-Path $Source).Path
$destinationPath = [System.IO.Path]::GetFullPath($Destination)
$sizes = @(16, 24, 32, 48, 64, 128, 256)
$images = @()

$sourceImage = [System.Drawing.Image]::FromFile($sourcePath)
try {
    foreach ($size in $sizes) {
        $bitmap = New-Object System.Drawing.Bitmap $size, $size
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        try {
            $graphics.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
            $graphics.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $graphics.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
            $graphics.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
            $graphics.DrawImage($sourceImage, 0, 0, $size, $size)
        }
        finally {
            $graphics.Dispose()
        }
        $stream = New-Object System.IO.MemoryStream
        try {
            $bitmap.Save($stream, [System.Drawing.Imaging.ImageFormat]::Png)
            $images += ,($stream.ToArray())
        }
        finally {
            $stream.Dispose()
            $bitmap.Dispose()
        }
    }
}
finally {
    $sourceImage.Dispose()
}

$offset = 6 + 16 * $images.Count
$file = [System.IO.File]::Create($destinationPath)
try {
    $writer = New-Object System.IO.BinaryWriter $file
    try {
        $writer.Write([UInt16]0)          # reserved
        $writer.Write([UInt16]1)          # type: icon
        $writer.Write([UInt16]$sizes.Count)
        for ($i = 0; $i -lt $sizes.Count; $i++) {
            $size = $sizes[$i]
            $writer.Write([Byte]$(if ($size -ge 256) { 0 } else { $size }))
            $writer.Write([Byte]$(if ($size -ge 256) { 0 } else { $size }))
            $writer.Write([Byte]0)        # palette count
            $writer.Write([Byte]0)        # reserved
            $writer.Write([UInt16]1)      # planes
            $writer.Write([UInt16]32)     # bpp
            $writer.Write([UInt32]$images[$i].Length)
            $writer.Write([UInt32]$offset)
            $offset += $images[$i].Length
        }
        foreach ($image in $images) {
            $writer.Write($image)
        }
    }
    finally {
        $writer.Dispose()
    }
}
finally {
    $file.Dispose()
}

Write-Output $destinationPath
