# Renders the livTvee app icon (the same mark as the sidebar logo, made opaque) at every
# Windows icon size, as PNGs in assets/icon/. scripts/pack-ico.py then bundles them into
# assets/icon/livtvee.ico, which build.rs embeds in livtvee.exe.
#
#   pwsh scripts/make-icon.ps1 ; python scripts/pack-ico.py
param([string]$OutDir = (Join-Path $PSScriptRoot "..\assets\icon"))

Add-Type -AssemblyName System.Drawing
New-Item -ItemType Directory -Force $OutDir | Out-Null

function New-RoundRect([single]$x, [single]$y, [single]$w, [single]$h, [single]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = 2 * $r
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

$blue = [System.Drawing.Color]::FromArgb(255, 64, 156, 255)   # theme PRIMARY
$red = [System.Drawing.Color]::FromArgb(255, 255, 69, 58)     # theme LIVE_RED

foreach ($n in 16, 20, 24, 32, 40, 48, 64, 128, 256) {
    $bmp = New-Object System.Drawing.Bitmap $n, $n, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.PixelOffsetMode = 'HighQuality'
    $g.Clear([System.Drawing.Color]::Transparent)

    # Tile: dark glass gradient, rounded like the in-app mark.
    $m = [Math]::Max(0, [Math]::Round($n * 0.04))
    $side = $n - 2 * $m
    $tile = New-RoundRect $m $m $side $side ($n * 0.22)
    $grad = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        (New-Object System.Drawing.PointF(0, $m)), (New-Object System.Drawing.PointF(0, ($n - $m))),
        [System.Drawing.Color]::FromArgb(255, 46, 48, 62), [System.Drawing.Color]::FromArgb(255, 12, 13, 18))
    $g.FillPath($grad, $tile)
    if ($n -ge 32) {
        # Light catching the top edge of the glass.
        $sheen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(46, 255, 255, 255)), ([Math]::Max(1, $n / 128))
        $g.SetClip($tile)
        $g.DrawPath($sheen, (New-RoundRect ($m + 0.5) ($m + 0.5) ($side - 1) ($side * 1.4) ($n * 0.22)))
        $g.ResetClip()
    }

    # TV glyph (same geometry as Icon::Tv in src/theme.rs): r = 0.42 × glyph size, glyph = 0.62 × tile.
    $c = $n / 2.0
    $r = $n * 0.62 * 0.42
    $sw = [Math]::Max(1.6, $n * 0.062)
    $pen = New-Object System.Drawing.Pen $blue, $sw
    $pen.StartCap = 'Round'; $pen.EndCap = 'Round'; $pen.LineJoin = 'Round'
    $bw = $r * 1.9; $bh = $r * 1.3
    $by = $c + $r * 0.15 - $bh / 2
    $g.DrawPath($pen, (New-RoundRect ($c - $bw / 2) $by $bw $bh ([Math]::Max(1.5, $r * 0.2))))
    $g.DrawLine($pen, ($c - $r * 0.45), ($c - $r * 0.95), $c, ($c - $r * 0.5))
    $g.DrawLine($pen, ($c + $r * 0.45), ($c - $r * 0.95), $c, ($c - $r * 0.5))

    # Live dot in the screen.
    $dr = [Math]::Max(1.6, $r * 0.2)
    $g.FillEllipse((New-Object System.Drawing.SolidBrush $red), ($c - $dr), ($by + $bh / 2 - $dr), (2 * $dr), (2 * $dr))

    $g.Dispose()
    $bmp.Save((Join-Path $OutDir "livtvee-$n.png"), [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
}
"Rendered icons to $OutDir"
