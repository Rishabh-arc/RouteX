//go:build windows

package winui

import (
	"fmt"
	"image"
	"image/color"
	"math"
	"runtime"
	"unsafe"

	"github.com/Rishabh-arc/RouteX/internal/desktop"
)

type bitmapInfoHeader struct {
	biSize          uint32
	biWidth         int32
	biHeight        int32
	biPlanes        uint16
	biBitCount      uint16
	biCompression   uint32
	biSizeImage     uint32
	biXPelsPerMeter int32
	biYPelsPerMeter int32
	biClrUsed       uint32
	biClrImportant  uint32
}

type winIconInfo struct {
	fIcon    int32
	xHotspot uint32
	yHotspot uint32
	hbmMask  uintptr
	hbmColor uintptr
}

// CreateHIcon renders the RouteX logo at size x size pixels into a Win32
// HICON handle for the tray. The tray uses the same picture as the taskbar and
// the shortcut, so the icon looks the same everywhere.
// Callers must release the returned handle with DestroyHIcon.
func CreateHIcon(view desktop.TrayView, size int) (uintptr, error) {
	if size < 1 {
		size = 16
	}
	return iconFromImage(logoImage(size))
}

// createLogoIcon is RouteX's logo, the same drawing as assets/routex.ico,
// for the window's taskbar button and Alt+Tab.
func createLogoIcon(size int) (uintptr, error) {
	return iconFromImage(logoImage(size))
}

// logoImage draws two peaks and a sun on a dark tile: the RouteX mark.
func logoImage(size int) *image.NRGBA {
	img := image.NewNRGBA(image.Rect(0, 0, size, size))
	type rgbF struct{ r, g, b float64 }
	panel := rgbF{0x14, 0x16, 0x1a}
	green := rgbF{0x3d, 0xdc, 0x97}
	blue := rgbF{0x4d, 0xa3, 0xff}
	sun := rgbF{0xff, 0xc8, 0x57}
	inside := func(x, y float64) bool {
		if x < 0.5 || x > 31.5 || y < 0.5 || y > 31.5 {
			return false
		}
		cx := math.Max(7.5, math.Min(x, 24.5))
		cy := math.Max(7.5, math.Min(y, 24.5))
		dx, dy := x-cx, y-cy
		return dx*dx+dy*dy <= 49
	}
	edge := func(px, py, ax, ay, bx, by float64) float64 {
		return (px-bx)*(ay-by) - (ax-bx)*(py-by)
	}
	inTri := func(x, y, ax, ay, bx, by, cx, cy float64) bool {
		d1 := edge(x, y, ax, ay, bx, by)
		d2 := edge(x, y, bx, by, cx, cy)
		d3 := edge(x, y, cx, cy, ax, ay)
		return !((d1 < 0 || d2 < 0 || d3 < 0) && (d1 > 0 || d2 > 0 || d3 > 0))
	}
	const ss = 4
	samples := float64(ss * ss)
	for py := 0; py < size; py++ {
		for px := 0; px < size; px++ {
			var r, g, b, a float64
			for sy := 0; sy < ss; sy++ {
				for sx := 0; sx < ss; sx++ {
					x := (float64(px) + (float64(sx)+0.5)/ss) * 32 / float64(size)
					y := (float64(py) + (float64(sy)+0.5)/ss) * 32 / float64(size)
					if !inside(x, y) {
						continue
					}
					c := panel
					if inTri(x, y, 22.5, 12.5, 14.5, 25.5, 30, 25.5) {
						c = blue
					} else if inTri(x, y, 12.5, 6.5, 2.5, 25.5, 22.5, 25.5) {
						c = green
					} else if dx, dy := x-25.6, y-7.6; dx*dx+dy*dy <= 2.1*2.1 {
						c = sun
					}
					r += c.r
					g += c.g
					b += c.b
					a++
				}
			}
			if a == 0 {
				continue
			}
			img.SetNRGBA(px, py, color.NRGBA{
				R: uint8(math.Round(r / a)), G: uint8(math.Round(g / a)), B: uint8(math.Round(b / a)),
				A: uint8(math.Round(a / samples * 255)),
			})
		}
	}
	return img
}

// iconFromImage makes a square picture into a Win32 HICON.
func iconFromImage(img *image.NRGBA) (uintptr, error) {
	size := img.Bounds().Dx()
	bmi := bitmapInfoHeader{
		biSize:     uint32(unsafe.Sizeof(bitmapInfoHeader{})),
		biWidth:    int32(size),
		biHeight:   -int32(size), // top-down DIB
		biPlanes:   1,
		biBitCount: 32,
	}
	var bits unsafe.Pointer
	hColor, _, err := procCreateDIBSection.Call(0, uintptr(unsafe.Pointer(&bmi)), 0, uintptr(unsafe.Pointer(&bits)), 0, 0)
	if hColor == 0 || bits == nil {
		return 0, fmt.Errorf("CreateDIBSection(%d): %w", size, err)
	}
	defer func() { _, _, _ = procDeleteObject.Call(hColor) }()

	dst := unsafe.Slice((*byte)(bits), size*size*4)
	src := img.Pix
	maskStride := ((size + 15) / 16) * 2
	mask := make([]byte, maskStride*size)
	for y := 0; y < size; y++ {
		for x := 0; x < size; x++ {
			off := (y*size + x) * 4
			r, g, b, a := src[off], src[off+1], src[off+2], src[off+3]
			dst[off+0] = b
			dst[off+1] = g
			dst[off+2] = r
			dst[off+3] = a
			if a == 0 {
				mask[y*maskStride+x/8] |= byte(0x80 >> (x % 8))
			}
		}
	}

	hMask, _, err := procCreateBitmap.Call(uintptr(size), uintptr(size), 1, 1, uintptr(unsafe.Pointer(&mask[0])))
	runtime.KeepAlive(mask)
	if hMask == 0 {
		return 0, fmt.Errorf("CreateBitmap mask(%d): %w", size, err)
	}
	defer func() { _, _, _ = procDeleteObject.Call(hMask) }()

	ii := winIconInfo{
		fIcon:    1,
		hbmMask:  hMask,
		hbmColor: hColor,
	}
	hIcon, _, err := procCreateIconIndirect.Call(uintptr(unsafe.Pointer(&ii)))
	if hIcon == 0 {
		return 0, fmt.Errorf("CreateIconIndirect(%d): %w", size, err)
	}
	return hIcon, nil
}

// DestroyHIcon releases an HICON created by CreateHIcon.
func DestroyHIcon(hIcon uintptr) {
	if hIcon != 0 {
		_, _, _ = procDestroyIcon.Call(hIcon)
	}
}
