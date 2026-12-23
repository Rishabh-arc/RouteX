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

// logoImage draws two crossing routes and a hub on a rounded dark tile: the
// RouteX mark, matching assets/routex.ico and ui/favicon.svg.
func logoImage(size int) *image.NRGBA {
	img := image.NewNRGBA(image.Rect(0, 0, size, size))
	type rgbF struct{ r, g, b float64 }
	type point struct{ x, y float64 }
	panel := rgbF{0x0c, 0x1b, 0x22}
	border := rgbF{0x1d, 0x46, 0x52}
	mint := rgbF{0x4f, 0xe3, 0xb0}
	cyan := rgbF{0x63, 0xd8, 0xea}
	amber := rgbF{0xff, 0xc5, 0x5c}

	cubic := func(p0, p1, p2, p3 point, t float64) point {
		u := 1 - t
		return point{
			x: u*u*u*p0.x + 3*u*u*t*p1.x + 3*u*t*t*p2.x + t*t*t*p3.x,
			y: u*u*u*p0.y + 3*u*u*t*p1.y + 3*u*t*t*p2.y + t*t*t*p3.y,
		}
	}
	curve := func(a, b, c, d, e, f, g, h point) []point {
		pts := make([]point, 0, 129)
		for i := 0; i <= 64; i++ {
			pts = append(pts, cubic(a, b, c, d, float64(i)/64))
		}
		for i := 1; i <= 64; i++ {
			pts = append(pts, cubic(e, f, g, h, float64(i)/64))
		}
		return pts
	}
	mintPath := curve(point{7, 8.5}, point{11.5, 8.5}, point{11.5, 16}, point{16, 16}, point{16, 16}, point{20.5, 16}, point{20.5, 23.5}, point{25, 23.5})
	cyanPath := curve(point{7, 23.5}, point{11.5, 23.5}, point{11.5, 16}, point{16, 16}, point{16, 16}, point{20.5, 16}, point{20.5, 8.5}, point{25, 8.5})
	segment := func(px, py, ax, ay, bx, by float64) float64 {
		dx, dy := bx-ax, by-ay
		length := dx*dx + dy*dy
		t := 0.0
		if length > 0 {
			t = math.Max(0, math.Min(1, ((px-ax)*dx+(py-ay)*dy)/length))
		}
		ex, ey := px-(ax+t*dx), py-(ay+t*dy)
		return math.Sqrt(ex*ex + ey*ey)
	}
	near := func(x, y float64, pts []point) bool {
		for i := 1; i < len(pts); i++ {
			if segment(x, y, pts[i-1].x, pts[i-1].y, pts[i].x, pts[i].y) <= 2.2 {
				return true
			}
		}
		return false
	}
	rounded := func(x, y, half, radius float64) bool {
		dx := math.Max(0, math.Abs(x-16)-(half-radius))
		dy := math.Max(0, math.Abs(y-16)-(half-radius))
		return dx*dx+dy*dy <= radius*radius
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
					if !rounded(x, y, 15.5, 8) {
						continue
					}
					c := panel
					if !rounded(x, y, 14.7, 7.2) {
						c = border
					}
					if near(x, y, cyanPath) {
						c = cyan
					}
					if near(x, y, mintPath) {
						c = mint
					}
					if dx, dy := x-16, y-16; dx*dx+dy*dy <= 4*4 {
						c = panel
						if dx*dx+dy*dy <= 2.5*2.5 {
							c = amber
						}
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
