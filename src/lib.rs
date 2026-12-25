use std::ffi::OsString;

pub mod collection;
pub mod lifecycle;
#[cfg(windows)]
#[allow(
    dead_code,
    reason = "Recovery is exercised by internal library and test hosts"
)]
mod recovery;
#[cfg(windows)]
#[allow(
    dead_code,
    reason = "Report module also exposes controlled test-host entry points"
)]
mod report;
pub mod resident;
#[cfg(windows)]
#[allow(
    dead_code,
    reason = "The storage connections are used by the M3 test host until the storage CLI is wired"
)]
mod storage;
#[cfg(windows)]
#[allow(
    dead_code,
    reason = "Timing is exercised by its integration targets before product wiring"
)]
mod timing;

const VERSION_LINE: &str = concat!("PlaytimeAtlas ", env!("CARGO_PKG_VERSION"), "\n");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    DefaultLaunch,
    Once,
    Tray,
    Dashboard,
    Report,
    Verify,
    Version,
    Help,
}

impl Mode {
    /// Only the default one-shot launch requests a browser after a successful refresh.
    pub fn opens_offline_report(self) -> bool {
        self == Self::DefaultLaunch
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct InvalidArgument;

/// Accepts native arguments after the executable name.
pub fn parse_mode(args: impl IntoIterator<Item = OsString>) -> Result<Mode, InvalidArgument> {
    let mut args = args.into_iter();
    let Some(arg) = args.next() else {
        return Ok(Mode::DefaultLaunch);
    };
    if args.next().is_some() {
        return Err(InvalidArgument);
    }
    match arg.to_str() {
        Some("--once") => Ok(Mode::Once),
        Some("--tray") => Ok(Mode::Tray),
        Some("--dashboard") => Ok(Mode::Dashboard),
        Some("--report") => Ok(Mode::Report),
        Some("--verify") => Ok(Mode::Verify),
        Some("--help") => Ok(Mode::Help),
        Some("--version") => Ok(Mode::Version),
        _ => Err(InvalidArgument),
    }
}

/// Returns the version line when the sole argument is the version flag.
pub fn version_line(args: impl IntoIterator<Item = OsString>) -> Option<&'static str> {
    (parse_mode(args) == Ok(Mode::Version)).then_some(VERSION_LINE)
}

#[derive(Debug)]
pub enum ExecutionError {
    NotImplemented,
    Failed(std::io::Error),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Response {
    pub exit_code: u8,
    pub stdout: &'static str,
    pub stderr: &'static str,
}

impl Response {
    fn success(stdout: &'static str) -> Self {
        Self {
            exit_code: 0,
            stdout,
            stderr: "",
        }
    }

    fn error(exit_code: u8, stderr: &'static str) -> Self {
        Self {
            exit_code,
            stdout: "",
            stderr,
        }
    }
}

/// The executor is the only boundary to runtime services. M1 uses no stored preference.
pub fn dispatch(
    args: impl IntoIterator<Item = OsString>,
    prefer_tray: bool,
    execute: impl FnOnce(Mode) -> Result<(), ExecutionError>,
) -> Response {
    dispatch_response(args, prefer_tray, |mode| execution_response(execute(mode)))
}

fn execution_response(result: Result<(), ExecutionError>) -> Response {
    match result {
        Ok(()) => Response::success(""),
        Err(ExecutionError::Failed(_)) => Response::error(1, "EXECUTION_FAILED\n"),
        Err(ExecutionError::NotImplemented) => Response::error(3, "NOT_IMPLEMENTED\n"),
    }
}

pub fn cli_message(key: &str) -> &'static str {
    #[cfg(windows)]
    {
        use storage::schema::locale;
        let lang = std::env::var_os("LOCALAPPDATA")
            .filter(|s| !s.is_empty())
            .map_or(0, |s| locale::preference(std::path::Path::new(&s)));
        locale::text(locale::windows(lang), key)
    }
    #[cfg(not(windows))]
    {
        let _ = key;
        "PlaytimeAtlas requires Windows.\n"
    }
}
fn dispatch_response(
    args: impl IntoIterator<Item = OsString>,
    prefer_tray: bool,
    execute: impl FnOnce(Mode) -> Response,
) -> Response {
    let mode = match parse_mode(args) {
        Err(InvalidArgument) => return Response::error(2, "INVALID_ARGUMENT\n"),
        Ok(Mode::Help) => return Response::success(cli_message("cli.help")),
        Ok(Mode::Version) => return Response::success(VERSION_LINE),
        Ok(Mode::DefaultLaunch) if prefer_tray => Mode::Tray,
        Ok(mode) => mode,
    };
    execute(mode)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn resident_accepts_next_client_after_early_disconnect() -> std::io::Result<()> {
        resident::instance::tests::accepts_next_client_after_early_disconnect()
    }

    #[test]
    fn version_uses_the_package_version() {
        let expected = format!("PlaytimeAtlas {}\n", env!("CARGO_PKG_VERSION"));
        assert_eq!(version_line(["--version".into()]), Some(expected.as_str()));
    }

    #[test]
    fn other_invocations_have_no_version_output() {
        for arguments in [
            &[][..],
            &["--once"],
            &["--version", "extra"],
            &["", "--version"],
        ] {
            assert_eq!(version_line(arguments.iter().map(OsString::from)), None);
        }
    }

    #[test]
    fn dispatch_preserves_each_intent_and_the_open_report_policy() {
        let cases: &[(&[&str], Mode, bool)] = &[
            (&[], Mode::DefaultLaunch, true),
            (&["--once"], Mode::Once, false),
            (&["--tray"], Mode::Tray, false),
            (&["--dashboard"], Mode::Dashboard, false),
            (&["--report"], Mode::Report, false),
            (&["--verify"], Mode::Verify, false),
        ];
        for &(args, expected, open) in cases {
            assert_eq!(parse_mode(args.iter().map(OsString::from)), Ok(expected));
            for prefer_tray in [false, true] {
                let mut calls = Vec::new();
                let response = dispatch(args.iter().map(OsString::from), prefer_tray, |mode| {
                    calls.push((mode, mode.opens_offline_report()));
                    Err(ExecutionError::NotImplemented)
                });
                if args.is_empty() && prefer_tray {
                    assert_eq!(calls, [(Mode::Tray, false)]);
                } else {
                    assert_eq!(calls, [(expected, open)]);
                }
                assert_eq!(response, Response::error(3, "NOT_IMPLEMENTED\n"));
            }
        }
    }

    #[test]
    fn version_bypasses_the_executor() {
        assert_eq!(parse_mode(["--version".into()]), Ok(Mode::Version));
        let response = dispatch(["--version".into()], true, |_| {
            panic!("unexpected execution")
        });
        assert_eq!(response, Response::success(VERSION_LINE));
    }

    fn assert_invalid(args: Vec<OsString>) {
        assert_eq!(parse_mode(args.clone()), Err(InvalidArgument));
        let response = dispatch(args, true, |_| panic!("unexpected execution"));
        assert_eq!(response, Response::error(2, "INVALID_ARGUMENT\n"));
    }

    #[test]
    fn invalid_arguments_never_reach_the_executor() {
        let cases: &[&[&str]] = &[
            &["--once", "--tray"],
            &["--once", "--once"],
            &["--version", "--bad"],
            &["--report", "extra"],
            &[""],
            &["--ONCE"],
            &["--once=1"],
            &["--unknown-private-sample"],
            &["position"],
        ];
        for args in cases {
            assert_invalid(args.iter().map(OsString::from).collect());
        }
    }

    #[cfg(windows)]
    #[test]
    fn unpaired_surrogate_is_an_invalid_native_argument() {
        use std::os::windows::ffi::OsStringExt;
        assert_invalid(vec![OsString::from_wide(&[0xd800])]);
    }

    #[test]
    fn execution_results_are_distinct_and_do_not_echo_errors() {
        let failure = std::io::Error::other(r"synthetic\private-sample");
        for (result, code, message) in [
            (
                Err(ExecutionError::Failed(failure)),
                1,
                "EXECUTION_FAILED\n",
            ),
            (Ok(()), 0, ""),
            (Err(ExecutionError::NotImplemented), 3, "NOT_IMPLEMENTED\n"),
        ] {
            let response = dispatch(["--once".into()], false, |_| result);
            assert_eq!(
                response,
                Response {
                    exit_code: code,
                    stdout: "",
                    stderr: message
                }
            );
        }
    }
}
