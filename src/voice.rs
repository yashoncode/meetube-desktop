//! What is said into the microphone, as words, by Windows' own speech recognition. Nothing here
//! records or keeps the sound, and what was said is never logged.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

use windows::Devices::Enumeration::{DeviceAccessInformation, DeviceAccessStatus, DeviceClass};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Globalization::Language;
use windows::Media::SpeechRecognition::{SpeechRecognitionResultStatus as Status, SpeechRecognitionScenario, SpeechRecognitionTopicConstraint, SpeechRecognizer};
use windows::System::UserProfile::GlobalizationPreferences;
use windows::core::{HSTRING, Result as WinResult};

pub enum Heard {
    /// So far.
    Words(String),
    Done(String),
    Failed(Error),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Error {
    Blocked,
    OnlineOff,
    Language,
    NoMic,
    Network,
    Nothing,
    Other,
}

impl Error {
    /// Why, and what to do.
    pub fn text(self) -> &'static str {
        match self {
            Self::Blocked => "Windows keeps the microphone from MeeTube. In the privacy settings, turn on Microphone access and Let desktop apps access your microphone.",
            Self::OnlineOff => "Online speech recognition is off in Windows. Voice search needs it: turn it on in the privacy settings.",
            Self::Language => "Windows can't recognise speech in your language yet. Add its speech pack in the language settings.",
            Self::NoMic => "No microphone was found. Plug one in, or pick one in the sound settings.",
            Self::Network => "Windows' speech recognition couldn't be reached. Check the connection.",
            Self::Nothing => "Nothing was heard. Speak a little closer to the microphone.",
            Self::Other => "Windows' speech recognition didn't start. Try again in a moment.",
        }
    }

    /// The page of Windows' settings where it is put right.
    pub fn settings(self) -> Option<&'static str> {
        match self {
            Self::Blocked => Some("ms-settings:privacy-microphone"),
            Self::OnlineOff => Some("ms-settings:privacy-speech"),
            Self::Language => Some("ms-settings:regionlanguage"),
            Self::NoMic => Some("ms-settings:sound"),
            _ => None,
        }
    }

    fn of_code(code: i32) -> Self {
        match code as u32 {
            0x8007_0005 => Self::Blocked,
            0x8004_5509 => Self::OnlineOff,
            // MF_E_NO_CAPTURE_DEVICES_AVAILABLE
            0xC00D_ABE0 => Self::NoMic,
            _ => Self::Other,
        }
    }

    fn of_status(status: Status) -> Self {
        match status {
            Status::MicrophoneUnavailable => Self::NoMic,
            Status::NetworkFailure => Self::Network,
            Status::TopicLanguageNotSupported | Status::GrammarLanguageMismatch => Self::Language,
            Status::Success | Status::TimeoutExceeded | Status::PauseLimitExceeded | Status::AudioQualityFailure => Self::Nothing,
            _ => Self::Other,
        }
    }
}

impl From<windows::core::Error> for Error {
    fn from(e: windows::core::Error) -> Self {
        log::warn!("speech recognition: {:#010x}", e.code().0);
        Self::of_code(e.code().0)
    }
}

/// Listening goes on until this is dropped, or the speaker stops.
pub struct Listen(Arc<AtomicBool>);

impl Drop for Listen {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
    }
}

type Tell = Arc<dyn Fn(Heard) + Send + Sync>;

pub fn listen(tell: Tell) -> Listen {
    let stop = Arc::new(AtomicBool::new(false));
    let listen = Listen(stop.clone());
    std::thread::spawn(move || {
        // Tests on screen say here what is heard: the microphone stays off.
        #[cfg(debug_assertions)]
        if let Some(what) = std::env::var_os("MEETUBE_VOICE") {
            return pretend(&what.to_string_lossy(), &stop, &tell);
        }
        // None: it was cancelled.
        if let Some(got) = recognise(&stop, &tell).transpose() {
            tell(got.map_or_else(Heard::Failed, Heard::Done));
        }
    });
    listen
}

fn recognise(stop: &AtomicBool, tell: &Tell) -> Result<Option<String>, Error> {
    let access = DeviceAccessInformation::CreateFromDeviceClass(DeviceClass::AudioCapture)?.CurrentStatus()?;
    if matches!(access, DeviceAccessStatus::DeniedByUser | DeviceAccessStatus::DeniedBySystem) {
        return Err(Error::Blocked);
    }
    let Some(r) = ready(stop)? else { return Ok(None) };
    let got = hear(&r, stop, tell);
    // Lets go of the microphone now, not when the last reference goes.
    let _ = r.Close();
    got
}

/// The recogniser, all set. The microphone is still off.
fn ready(stop: &AtomicBool) -> Result<Option<SpeechRecognizer>, Error> {
    let r = SpeechRecognizer::Create(&language()?)?;
    let span = |ms: i64| TimeSpan { Duration: ms * 10_000 };
    r.Timeouts()?.SetInitialSilenceTimeout(span(6000))?;
    r.Timeouts()?.SetEndSilenceTimeout(span(1000))?;
    r.Timeouts()?.SetBabbleTimeout(span(10_000))?;
    r.Constraints()?.Append(&SpeechRecognitionTopicConstraint::Create(SpeechRecognitionScenario::WebSearch, &HSTRING::from("search"))?)?;
    let op = r.CompileConstraintsAsync()?;
    if !finished(stop, || Ok(op.Status()?.0 == 0))? {
        let _ = op.Cancel();
        return Ok(None);
    }
    match op.GetResults()?.Status()? {
        Status::Success => Ok(Some(r)),
        s => Err(Error::of_status(s)),
    }
}

fn hear(r: &SpeechRecognizer, stop: &AtomicBool, tell: &Tell) -> Result<Option<String>, Error> {
    let t = tell.clone();
    r.HypothesisGenerated(&TypedEventHandler::new(move |_, e: windows::core::Ref<windows::Media::SpeechRecognition::SpeechRecognitionHypothesisGeneratedEventArgs>| {
        t(Heard::Words(e.ok()?.Hypothesis()?.Text()?.to_string()));
        Ok(())
    }))?;
    if stop.load(Relaxed) {
        return Ok(None);
    }
    let op = r.RecognizeAsync()?;
    if !finished(stop, || Ok(op.Status()?.0 == 0))? {
        let _ = op.Cancel();
        return Ok(None);
    }
    let got = op.GetResults()?;
    let (status, text) = (got.Status()?, got.Text()?.to_string());
    if status == Status::Success && !text.trim().is_empty() { Ok(Some(text)) } else { Err(Error::of_status(status)) }
}

/// Waits while it is `going`; false when told to stop first.
fn finished(stop: &AtomicBool, going: impl Fn() -> WinResult<bool>) -> WinResult<bool> {
    while going()? {
        if stop.load(Relaxed) {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    Ok(!stop.load(Relaxed))
}

/// The first of the user's languages Windows can recognise.
fn language() -> Result<Language, Error> {
    let known: Vec<Language> = SpeechRecognizer::SupportedTopicLanguages()?.into_iter().collect();
    let tags = known.iter().map(|l| Ok(l.LanguageTag()?.to_string())).collect::<WinResult<Vec<_>>>()?;
    let wanted: Vec<String> = GlobalizationPreferences::Languages()?.into_iter().map(|l| l.to_string()).collect();
    pick(&wanted, &tags).map(|i| known[i].clone()).ok_or(Error::Language)
}

/// Which of `known` suits the first of `wanted` that any does: the same, or of another country.
fn pick(wanted: &[String], known: &[String]) -> Option<usize> {
    let main = |t: &str| t.split('-').next().unwrap_or(t).to_ascii_lowercase();
    wanted.iter().find_map(|w| known.iter().position(|k| k.eq_ignore_ascii_case(w)).or_else(|| known.iter().position(|k| main(k) == main(w))))
}

#[cfg(debug_assertions)]
fn pretend(what: &str, stop: &AtomicBool, tell: &Tell) {
    let error = match what {
        "words" => None,
        "blocked" => Some(Error::Blocked),
        "online" => Some(Error::OnlineOff),
        "language" => Some(Error::Language),
        "nomic" => Some(Error::NoMic),
        "network" => Some(Error::Network),
        "nothing" => Some(Error::Nothing),
        "other" => Some(Error::Other),
        // Listens on, in silence.
        _ => return,
    };
    let said = ["lofi", "lofi hip hop", "lofi hip hop radio"];
    for words in said.iter().filter(|_| error.is_none()) {
        std::thread::sleep(Duration::from_secs(1));
        if stop.load(Relaxed) {
            return;
        }
        tell(Heard::Words(words.to_string()));
    }
    std::thread::sleep(Duration::from_secs(1));
    if !stop.load(Relaxed) {
        tell(error.map_or_else(|| Heard::Done(said[2].into()), Heard::Failed));
    }
}

// None of these may call `hear`, `recognise` or `listen`: they would open the microphone.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_say_what_is_wrong() {
        for (code, e) in [(0x8004_5509u32, Error::OnlineOff), (0x8007_0005, Error::Blocked), (0xC00D_ABE0, Error::NoMic), (0x8000_4005, Error::Other)] {
            assert_eq!(Error::of_code(code as i32), e);
        }
        assert_eq!(Error::of_status(Status::MicrophoneUnavailable), Error::NoMic);
        assert_eq!(Error::of_status(Status::TimeoutExceeded), Error::Nothing);
    }

    #[test]
    fn the_users_first_language_that_works() {
        let s = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let known = s(&["en-US", "en-IN", "de-DE"]);
        assert_eq!(pick(&s(&["te", "en-in"]), &known), Some(1));
        assert_eq!(pick(&s(&["de-AT", "en-US"]), &known), Some(2));
        assert_eq!(pick(&s(&["te"]), &known), None);
    }

    /// Needs this computer's languages, and the network. It doesn't listen.
    #[test]
    #[ignore]
    fn the_recogniser_gets_ready() {
        let r = ready(&AtomicBool::new(false)).unwrap().unwrap();
        println!("ready in {}", r.CurrentLanguage().unwrap().LanguageTag().unwrap());
        r.Close().unwrap();
    }
}
