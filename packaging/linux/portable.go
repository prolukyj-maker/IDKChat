// The build script places the desktop runtime archive beside this file.
package main

import (
	"archive/tar"
	"bytes"
	"compress/gzip"
	_ "embed"
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"syscall"
)

//go:embed runtime.tar.gz
var payload []byte

// Set at build time to the checksum of the embedded runtime.
var buildID string

func extract(dir string) error {
	compressed, err := gzip.NewReader(bytes.NewReader(payload))
	if err != nil {
		return err
	}
	defer compressed.Close()
	archive := tar.NewReader(compressed)
	for {
		entry, err := archive.Next()
		if errors.Is(err, io.EOF) {
			return nil
		}
		if err != nil {
			return err
		}
		if !filepath.IsLocal(entry.Name) {
			return fmt.Errorf("ruta de archivo inválida: %s", entry.Name)
		}
		name := filepath.Join(dir, entry.Name)
		switch entry.Typeflag {
		case tar.TypeDir:
			if err := os.MkdirAll(name, 0700); err != nil {
				return err
			}
		case tar.TypeReg:
			file, err := os.OpenFile(name, os.O_CREATE|os.O_EXCL|os.O_WRONLY, os.FileMode(entry.Mode)&0700)
			if err != nil {
				return err
			}
			_, err = io.Copy(file, archive)
			closeErr := file.Close()
			if err != nil {
				return err
			}
			if closeErr != nil {
				return closeErr
			}
		default:
			return fmt.Errorf("tipo de archivo inesperado: %s", entry.Name)
		}
	}
}

func launch() error {
	cache, err := os.UserCacheDir()
	if err != nil {
		return err
	}
	parent := filepath.Join(cache, "idkchat-portable")
	dir := filepath.Join(parent, buildID)
	exe := filepath.Join(dir, "idkchat")
	if _, err := os.Stat(exe); errors.Is(err, os.ErrNotExist) {
		if err := os.MkdirAll(parent, 0700); err != nil {
			return err
		}
		stage, err := os.MkdirTemp(parent, ".extract-")
		if err != nil {
			return err
		}
		defer os.RemoveAll(stage)
		if err := extract(stage); err != nil {
			return err
		}
		if err := os.Rename(stage, dir); err != nil {
			// Another process may have just finished extracting the same build.
			if _, statErr := os.Stat(exe); statErr != nil {
				return err
			}
			if err := os.RemoveAll(stage); err != nil {
				return err
			}
		}
	} else if err != nil {
		return err
	}
	// Keep the bundled tools ahead of any system installation.
	binPath := filepath.Join(dir, "media", "bin")
	if previous := os.Getenv("PATH"); previous != "" {
		binPath += ":" + previous
	}
	if err := os.Setenv("PATH", binPath); err != nil {
		return err
	}

	// Prefer libraries compatible with the host's display and GPU drivers.
	loader := "/lib64/ld-linux-x86-64.so.2"
	if _, err := os.Stat(loader); err != nil {
		return fmt.Errorf("se requiere Linux x86-64 con glibc: %w", err)
	}
	if err := exec.Command(loader, "--list", exe).Run(); err != nil {
		libs := filepath.Join(dir, "compat-libs")
		if previous := os.Getenv("LD_LIBRARY_PATH"); previous != "" {
			libs += ":" + previous
		}
		if err := os.Setenv("LD_LIBRARY_PATH", libs); err != nil {
			return err
		}
	}
	original, err := os.Executable()
	if err != nil {
		return err
	}
	if err := os.Setenv("IDKCHAT_PORTABLE_FILE", original); err != nil {
		return err
	}
	return syscall.Exec(exe, append([]string{exe}, os.Args[1:]...), os.Environ())
}

func main() {
	if err := launch(); err != nil {
		fmt.Fprintln(os.Stderr, "IDKChat:", err)
		os.Exit(1)
	}
}
