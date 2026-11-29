# Draws UMM's icon at every size the app uses: icon.png (512), 32x32.png, icon.ico (16 to
# 256) and the copy the UI shows (ui/icon.png). Windows only: it uses System.Drawing and the
# Impact font. Run from anywhere: pwsh crates/umm-app/icons/make-icons.ps1
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = "Stop"
$here = $PSScriptRoot

# Each size is drawn on its own, not scaled down from the big one, so the letters stay crisp.
function New-Icon([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    # The rounded square, teal at the top left to indigo at the bottom right.
    $r = [float]($size * $(if ($size -le 32) { 0.18 } else { 0.2 }))
    $sq = New-Object System.Drawing.Drawing2D.GraphicsPath
    $s = [float]$size
    $sq.AddArc(0, 0, 2 * $r, 2 * $r, 180, 90)
    $sq.AddArc($s - 2 * $r, 0, 2 * $r, 2 * $r, 270, 90)
    $sq.AddArc($s - 2 * $r, $s - 2 * $r, 2 * $r, 2 * $r, 0, 90)
    $sq.AddArc(0, $s - 2 * $r, 2 * $r, 2 * $r, 90, 90)
    $sq.CloseFigure()
    $grad = New-Object System.Drawing.Drawing2D.LinearGradientBrush (New-Object System.Drawing.PointF 0, 0), (New-Object System.Drawing.PointF $s, $s), ([System.Drawing.Color]::FromArgb(0x27, 0xA6, 0xA4)), ([System.Drawing.Color]::FromArgb(0x4B, 0x48, 0xE0))
    $g.FillPath($grad, $sq)

    # At 16 px a font's letters blur into each other: "UMM" is drawn pixel by pixel instead.
    if ($size -eq 16) {
        $glyphs = @(
            "X.X.X...X.X...X",
            "X.X.XX.XX.XX.XX",
            "X.X.X.X.X.X.X.X",
            "X.X.X...X.X...X",
            "X.X.X...X.X...X",
            "X.X.X...X.X...X",
            "XXX.X...X.X...X"
        )
        for ($y = 0; $y -lt $glyphs.Count; $y++) {
            for ($x = 0; $x -lt $glyphs[$y].Length; $x++) {
                if ($glyphs[$y][$x] -eq 'X') { $bmp.SetPixel($x + 1, $y + 4, [System.Drawing.Color]::White) }
            }
        }
        $g.Dispose()
        return $bmp
    }

    # "UMM", fitted by its drawn outline (not the font's line box) and centred.
    $text = New-Object System.Drawing.Drawing2D.GraphicsPath
    $font = New-Object System.Drawing.FontFamily "Impact"
    $text.AddString("UMM", $font, [int][System.Drawing.FontStyle]::Regular, 100, (New-Object System.Drawing.PointF 0, 0), [System.Drawing.StringFormat]::GenericTypographic)
    $b = $text.GetBounds()
    # The same proportions at every size, so the big icon looks like the taskbar's.
    $width = $s * 0.8
    $k = $width / $b.Width
    $m = New-Object System.Drawing.Drawing2D.Matrix
    $m.Translate(($s - $b.Width * $k) / 2, ($s - $b.Height * $k) / 2)
    $m.Scale($k, $k)
    $m.Translate(-$b.X, -$b.Y)
    $text.Transform($m)
    $g.FillPath([System.Drawing.Brushes]::White, $text)

    $g.Dispose()
    return $bmp
}

function Get-PngBytes([int]$size) {
    $bmp = New-Icon $size
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    return , $ms.ToArray()
}

[System.IO.File]::WriteAllBytes("$here/icon.png", (Get-PngBytes 512))
[System.IO.File]::WriteAllBytes("$here/../ui/icon.png", (Get-PngBytes 512))
[System.IO.File]::WriteAllBytes("$here/32x32.png", (Get-PngBytes 32))

# icon.ico: a PNG per size, as Windows has read them since Vista.
$sizes = 16, 24, 32, 48, 64, 128, 256
$pngs = $sizes | ForEach-Object { , (Get-PngBytes $_) }
$out = New-Object System.IO.MemoryStream
$w = New-Object System.IO.BinaryWriter $out
$w.Write([uint16]0); $w.Write([uint16]1); $w.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $d = $sizes[$i] % 256  # 256 is written as 0
    $w.Write([byte]$d); $w.Write([byte]$d); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([uint16]1); $w.Write([uint16]32)
    $w.Write([uint32]$pngs[$i].Length); $w.Write([uint32]$offset)
    $offset += $pngs[$i].Length
}
foreach ($p in $pngs) { $w.Write($p) }
$w.Flush()
[System.IO.File]::WriteAllBytes("$here/icon.ico", $out.ToArray())
"Wrote icon.png, 32x32.png, icon.ico and ui/icon.png"
