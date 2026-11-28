// Build with the generated payload and pinned runtime metadata beside this file.
package main

import (
	_ "embed"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
)

//go:embed payload.zip
var payload []byte

//go:embed install.ps1
var script string

//go:embed runtime.json
var runtimeInfo []byte

func install() error {
	dir, err := os.MkdirTemp("", "IDKChat-")
	if err != nil {
		return err
	}
	defer os.RemoveAll(dir)
	if err := os.WriteFile(filepath.Join(dir, "payload.zip"), payload, 0600); err != nil {
		return err
	}
	if err := os.WriteFile(filepath.Join(dir, "runtime.json"), runtimeInfo, 0600); err != nil {
		return err
	}
	ps := filepath.Join(os.Getenv("SystemRoot"), "System32", "WindowsPowerShell", "v1.0", "powershell.exe")
	cmd := exec.Command(ps, "-NoProfile", "-NonInteractive", "-Command", script)
	if len(os.Args) == 3 && os.Args[1] == "--update" {
		pid, err := strconv.Atoi(os.Args[2])
		if err != nil || pid <= 0 {
			return fmt.Errorf("PID inválido")
		}
		cmd.Env = append(os.Environ(), "IDKCHAT_UPDATE_PID="+strconv.Itoa(pid))
	}
	cmd.Dir = dir
	cmd.Stdout, cmd.Stderr = os.Stdout, os.Stderr
	return cmd.Run()
}

func main() {
	fmt.Println("Instalando IDKChat...")
	err := install()
	if err != nil {
		fmt.Println("Error:", err)
	} else {
		fmt.Println("IDKChat instalado. Abre la aplicacion desde Inicio.")
	}
	if err != nil || len(os.Args) == 1 {
		fmt.Println("Pulsa Enter para cerrar.")
		fmt.Scanln()
	}
	if err != nil {
		os.Exit(1)
	}
}
