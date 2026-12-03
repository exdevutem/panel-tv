//! Instalación como servicio systemd (Debian/Ubuntu): `sudo panel-tv install-service`.

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

pub const NAME: &str = "panel-tv";
const BIN: &str = "/usr/local/bin/panel-tv";
const DATA: &str = "/var/lib/panel-tv";
const ENV_DIR: &str = "/etc/panel-tv";
const ENV_FILE: &str = "/etc/panel-tv/panel-tv.env";
const UNIT: &str = "/etc/systemd/system/panel-tv.service";

/// Texto del archivo `.service`.
pub fn render_unit(bin: &str, user: &str, data_dir: &str, env_file: &str) -> String {
    format!(
        "[Unit]\n\
         Description=Panel TV ExDev\n\
         After=network-online.target\n\
         Wants=network-online.target\n\
         \n\
         [Service]\n\
         Type=simple\n\
         User={user}\n\
         Group={user}\n\
         WorkingDirectory={data_dir}\n\
         Environment=DATA_DIR={data_dir}\n\
         EnvironmentFile=-{env_file}\n\
         ExecStart={bin}\n\
         Restart=always\n\
         RestartSec=5\n\
         AmbientCapabilities=CAP_NET_BIND_SERVICE\n\
         CapabilityBoundingSet=CAP_NET_BIND_SERVICE\n\
         NoNewPrivileges=true\n\
         ProtectSystem=strict\n\
         ProtectHome=true\n\
         PrivateTmp=true\n\
         ReadWritePaths={data_dir}\n\
         \n\
         [Install]\n\
         WantedBy=multi-user.target\n"
    )
}

fn is_data_dir(line: &str) -> bool {
    let l = line.trim_start();
    l.strip_prefix("export ").unwrap_or(l).trim_start().starts_with("DATA_DIR=")
}

/// Quita `DATA_DIR` del .env copiado: en el servicio lo fija la unidad (la carpeta escribible).
pub fn strip_data_dir(text: &str) -> String {
    text.lines().filter(|l| !is_data_dir(l)).map(|l| format!("{l}\n")).collect()
}

fn run(cmd: &str, args: &[&str]) -> Result<()> {
    let st = Command::new(cmd).args(args).status().with_context(|| format!("no se pudo ejecutar {cmd}"))?;
    if !st.success() {
        bail!("`{cmd} {}` terminó con {st}", args.join(" "));
    }
    Ok(())
}

fn succeeds(cmd: &str, args: &[&str]) -> bool {
    Command::new(cmd).args(args).output().map(|o| o.status.success()).unwrap_or(false)
}

fn ensure_root() -> Result<()> {
    if cfg!(not(target_os = "linux")) {
        bail!("el servicio solo se puede instalar en Linux con systemd (Debian/Ubuntu)");
    }
    let out = Command::new("id").arg("-u").output().context("no se pudo ejecutar `id -u`")?;
    if String::from_utf8_lossy(&out.stdout).trim() != "0" {
        bail!("hay que ejecutarlo como root: sudo panel-tv install-service");
    }
    Ok(())
}

/// `panel-tv install-service [--user NOMBRE] [--env-file RUTA]`
pub fn install(args: &[String]) -> Result<()> {
    ensure_root()?;
    let mut user = NAME.to_string();
    let mut env_src: Option<PathBuf> = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--user" => user = it.next().context("--user necesita un valor")?.clone(),
            "--env-file" => env_src = Some(it.next().context("--env-file necesita una ruta")?.into()),
            otro => bail!("opción desconocida: {otro}"),
        }
    }
    // Sin --env-file se usa ./.env si existe
    let env_src = env_src.or_else(|| Some(PathBuf::from(".env")).filter(|p| p.exists()));

    // 1. Binario (las páginas web van embebidas en él)
    let exe = std::env::current_exe()?.canonicalize()?;
    if exe != Path::new(BIN) {
        // Se copia a un nombre temporal y se renombra: permite reinstalar con el servicio corriendo
        let tmp = format!("{BIN}.new");
        std::fs::copy(&exe, &tmp).with_context(|| format!("copiando el binario a {tmp}"))?;
        std::fs::rename(&tmp, BIN)?;
    }
    run("chmod", &["755", BIN])?;
    println!("✔ binario en {BIN}");

    // 2. Usuario de sistema y carpeta de datos
    if !succeeds("id", &["-u", &user]) {
        run("useradd", &["--system", "--no-create-home", "--shell", "/usr/sbin/nologin", &user])?;
        println!("✔ usuario de sistema «{user}» creado");
    }
    std::fs::create_dir_all(DATA)?;
    run("chown", &["-R", &format!("{user}:{user}"), DATA])?;
    run("chmod", &["750", DATA])?;

    // 3. Archivo de variables (nunca se pisa uno existente)
    std::fs::create_dir_all(ENV_DIR)?;
    if Path::new(ENV_FILE).exists() {
        println!("• {ENV_FILE} ya existe, no se modifica");
        if std::fs::read_to_string(ENV_FILE).map(|t| t.lines().any(is_data_dir)).unwrap_or(false) {
            println!("  ⚠ define DATA_DIR: debe apuntar a {DATA} (o quitarlo) o el servicio no podrá escribir");
        }
    } else {
        match &env_src {
            Some(src) => {
                let text = std::fs::read_to_string(src).with_context(|| format!("leyendo {}", src.display()))?;
                std::fs::write(ENV_FILE, strip_data_dir(&text))?;
                println!("✔ variables copiadas de {} a {ENV_FILE}", src.display());
            }
            None => {
                std::fs::write(ENV_FILE, "PORT=8080\nPUBLIC_URL=http://localhost:8080\n")?;
                println!("✔ creado {ENV_FILE} mínimo: complétalo con tus credenciales");
            }
        }
    }
    run("chown", &[&format!("root:{user}"), ENV_FILE])?;
    run("chmod", &["640", ENV_FILE])?; // contiene secretos

    // 4. Unidad systemd, activar al arranque y arrancar ya
    std::fs::write(UNIT, render_unit(BIN, &user, DATA, ENV_FILE))?;
    run("systemctl", &["daemon-reload"])?;
    run("systemctl", &["enable", NAME])?;
    run("systemctl", &["restart", NAME])?;
    println!("✔ servicio «{NAME}» activado al arranque y en ejecución");
    println!("\nEstado:  systemctl status {NAME}\nLogs:    journalctl -u {NAME} -f\nConfig:  {ENV_FILE} (luego: systemctl restart {NAME})");
    Ok(())
}

/// `panel-tv uninstall-service [--purge]`: `--purge` borra también datos y configuración.
pub fn uninstall(args: &[String]) -> Result<()> {
    ensure_root()?;
    let purge = args.iter().any(|a| a == "--purge");
    if let Some(otro) = args.iter().find(|a| *a != "--purge") {
        bail!("opción desconocida: {otro}");
    }
    let _ = run("systemctl", &["disable", "--now", NAME]);
    let _ = std::fs::remove_file(UNIT);
    let _ = std::fs::remove_file(BIN);
    run("systemctl", &["daemon-reload"])?;
    println!("✔ servicio «{NAME}» desinstalado");
    if purge {
        let _ = std::fs::remove_dir_all(DATA);
        let _ = std::fs::remove_dir_all(ENV_DIR);
        println!("✔ borrados {DATA} y {ENV_DIR}");
    } else {
        println!("• se conservaron {DATA} y {ENV_DIR} (usa --purge para borrarlos)");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{render_unit, strip_data_dir};

    #[test]
    fn strips_data_dir_only() {
        assert_eq!(strip_data_dir("A=1\nDATA_DIR=./data\n export DATA_DIR=/x\nB=2\n"), "A=1\nB=2\n");
    }

    #[test]
    fn unit_has_expected_fields() {
        let u = render_unit("/usr/local/bin/panel-tv", "panel-tv", "/var/lib/panel-tv", "/etc/panel-tv/panel-tv.env");
        assert!(u.contains("ExecStart=/usr/local/bin/panel-tv\n"));
        assert!(u.contains("User=panel-tv\n"));
        assert!(u.contains("Environment=DATA_DIR=/var/lib/panel-tv\n"));
        assert!(u.contains("EnvironmentFile=-/etc/panel-tv/panel-tv.env\n"));
        assert!(u.contains("WorkingDirectory=/var/lib/panel-tv\n"));
        assert!(u.contains("AmbientCapabilities=CAP_NET_BIND_SERVICE\n"));
        assert!(u.contains("Restart=always\n"));
        assert!(u.contains("WantedBy=multi-user.target\n"));
    }
}
