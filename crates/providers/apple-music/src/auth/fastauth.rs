use crate::{
    auth::AuthError,
    shim::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue, USER_AGENT},
};

#[allow(dead_code)]
pub const URL: &str = "https://auth.itunes.apple.com/auth/v1/native/fast";

#[allow(dead_code)]
const AGENT: &str = "AMPLibraryAgent/1.7 (Windows 10.0.26300 x64; x64) \
Chromium/158.0.4370.45 build/156 (dt:2)";

#[allow(dead_code)]
pub fn headers() -> Result<HeaderMap, AuthError> {
    let mut headers = HeaderMap::new();

    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/x-apple-plist"),
    );
    headers.insert(ACCEPT, HeaderValue::from_static("*/*"));
    headers.insert(USER_AGENT, HeaderValue::from_static(AGENT));
    Ok(headers)
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[allow(dead_code)]
pub fn payload(email: &str, password: &str, guid: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
\"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
<plist version=\"1.0\"><dict>\
<key>appleId</key><string>{}</string>\
<key>attempt</key><string>1</string>\
<key>createSession</key><string>true</string>\
<key>credentialSource</key><integer>5</integer>\
<key>guid</key><string>{}</string>\
<key>isSilentAuthentication</key><false/>\
<key>password</key><string>{}</string>\
<key>passwordSettings</key><dict><key>free</key><string>always</string>\
<key>paid</key><string>always</string></dict>\
<key>rmp</key><string>0</string>\
<key>why</key><string>signIn</string>\
</dict></plist>",
        escape(email),
        escape(guid),
        escape(password)
    )
}

#[allow(dead_code)]
pub struct Answer {
    body: String,
}

#[allow(dead_code)]
impl Answer {
    pub fn parse(bytes: &[u8]) -> Result<Self, AuthError> {
        Ok(Self {
            body: String::from_utf8_lossy(bytes).to_string(),
        })
    }

    fn field(&self, key: &str) -> Option<String> {
        let marker = format!("<key>{key}</key>");
        let rest = self.body.split(&marker).nth(1)?;
        let start = rest.find('<')?;

        let tail = &rest[start..];

        if tail.starts_with("<string>") {
            let value = tail.trim_start_matches("<string>");
            let end = value.find("</string>")?;

            return Some(value[..end].to_string());
        }

        if tail.starts_with("<true/>") {
            return Some("true".into());
        }

        if tail.starts_with("<false/>") {
            return Some("false".into());
        }

        if tail.starts_with("<integer>") {
            let value = tail.trim_start_matches("<integer>");
            let end = value.find("</integer>")?;

            return Some(value[..end].to_string());
        }
        None
    }

    pub fn allowed(&self) -> bool {
        self.field("m-allowed").as_deref() == Some("true")
    }

    pub fn dsid(&self) -> Option<String> {
        self.field("dsPersonId").or_else(|| self.field("dsid"))
    }

    pub fn display_name(&self) -> Option<String> {
        self.field("fullName")
    }

    pub fn action(&self) -> Option<String> {
        self.field("customerMessage")
    }

    pub fn needs_two_factor(&self) -> bool {
        self.body.contains("twoStep") || self.body.contains("verificationRequired")
    }

    pub fn session_id(&self) -> Option<String> {
        self.field("sessionId")
    }

    pub fn scnt(&self) -> Option<String> {
        self.field("scnt")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_fields_it_needs() {
        let body = b"<plist><dict><key>m-allowed</key><true/><key>dsPersonId</key>\
<string>12345</string></dict></plist>";
        let answer = Answer::parse(body).expect("parse");

        assert!(answer.allowed());
        assert_eq!(answer.dsid().as_deref(), Some("12345"));
    }

    #[test]
    fn payload_escapes_the_password() {
        let body = payload("a@b.c", "p&ss<word", "GUID");

        assert!(body.contains("p&amp;ss&lt;word"));
        assert!(body.contains("<key>guid</key><string>GUID</string>"));
    }
}
