#![allow(dead_code)]

use num_bigint::BigUint;
use num_traits::Num;
use sha2::{Digest, Sha256};

use crate::auth::AuthError;

const N_HEX: &str = concat!(
    "AC6BDB41324A9A9BF166DE5E1389582FAF72B6651987EE07FC3192943DB56050A37329CBB4A099ED819",
    "3E0757767A13DD52312AB4B03310DCD7F48A9DA04FD50E8083969EDB767B0CF6095179A163AB3661A05F",
    "BD5FAAAE82918A9962F0B93B855F97993EC975EEAA80D740ADBF4FF747359D041D5C33EA71D281E446B",
    "14773BCA97B43A23FB801676BD207A436C6481F1D2B9078717461A5B9D32E688F87748544523B524B0D",
    "57D5EA77A2775D2ECFA032CFBDBF52FB3786160279004E57AE6AF874E7303CE53299CCC041C7BC308D8",
    "2A5698F3A8D0C38271AE35F8E9DBFBB694B5C803D89F7AE435DE236D525F54759B65E372FCD68EF20FA",
    "7111F9E4AFF73"
);

pub struct Client {
    n: BigUint,
    g: BigUint,
    a: BigUint,
    a_public: BigUint,
    email: String,
    password: String,
}

pub struct Proof {
    pub client_public: String,
    pub client_proof: String,
    pub server_proof: String,

    pub session_key: Vec<u8>,
}

impl Proof {
    pub fn server_proof_bytes(&self) -> Vec<u8> {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD
            .decode(&self.server_proof)
            .unwrap_or_default()
    }

    pub fn client_proof_bytes(&self) -> Vec<u8> {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD
            .decode(&self.client_proof)
            .unwrap_or_default()
    }
}

fn hash(parts: &[&[u8]]) -> Vec<u8> {
    let mut digest = Sha256::new();

    for part in parts {
        digest.update(part);
    }
    digest.finalize().to_vec()
}

fn minimal(value: &BigUint) -> Vec<u8> {
    if value.bits() == 0 {
        return vec![0];
    }
    value.to_bytes_be()
}

fn pad(value: &BigUint, bytes: usize) -> Vec<u8> {
    let raw = value.to_bytes_be();
    let mut out = vec![0u8; bytes.max(raw.len())];

    let start = out.len() - raw.len();

    out[start..].copy_from_slice(&raw);
    out
}

fn pbkdf2(password: &[u8], salt: &[u8], iterations: u32) -> Vec<u8> {
    use hmac::{Hmac, Mac};
    type HmacSha256 = Hmac<Sha256>;

    let mut mac = <HmacSha256 as hmac::KeyInit>::new_from_slice(password).expect("hmac key");

    mac.update(salt);
    mac.update(&1u32.to_be_bytes());

    let mut previous = mac.finalize().into_bytes().to_vec();

    let mut output = previous.clone();

    for _ in 1..iterations {
        let mut mac = <HmacSha256 as hmac::KeyInit>::new_from_slice(password).expect("hmac key");

        mac.update(&previous);
        previous = mac.finalize().into_bytes().to_vec();

        for (target, value) in output.iter_mut().zip(previous.iter()) {
            *target ^= value;
        }
    }
    output
}

impl Client {
    pub fn new(email: &str, password: &str) -> Self {
        let n = BigUint::from_str_radix(N_HEX, 16).expect("modulus");
        let g = BigUint::from(2u32);
        let a = random_scalar(&n);

        let a_public = g.modpow(&a, &n);
        Self {
            n,
            g,
            a,
            a_public,
            email: email.to_string(),
            password: password.to_string(),
        }
    }

    pub fn with_secret(email: &str, password: &str, secret: &[u8]) -> Self {
        let n = BigUint::from_str_radix(N_HEX, 16).expect("modulus");
        let g = BigUint::from(2u32);
        let a = BigUint::from_bytes_be(secret) % &n;

        let a_public = g.modpow(&a, &n);
        Self {
            n,
            g,
            a,
            a_public,
            email: email.to_string(),
            password: password.to_string(),
        }
    }

    pub fn public_value(&self) -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(pad(&self.a_public, 256))
    }

    pub fn public_minimal(&self) -> Vec<u8> {
        minimal(&self.a_public)
    }

    pub fn public_bytes(&self) -> Vec<u8> {
        pad(&self.a_public, 256)
    }

    pub fn proof(
        &self,
        salt: &[u8],
        server_public: &[u8],
        iterations: u32,
        protocol: &str,
        _c: Option<&str>,
    ) -> Result<Proof, AuthError> {
        if protocol != "s2k" && protocol != "s2k_fo" {
            return Err(AuthError::Unexpected(200, "SRP protocol".into()));
        }

        let server = BigUint::from_bytes_be(server_public);

        if &server % &self.n == BigUint::from(0u32) {
            return Err(AuthError::Unexpected(200, "B is zero".into()));
        }

        let encoded_client = minimal(&self.a_public);
        let encoded_server = minimal(&server);
        let encoded_modulus = minimal(&self.n);
        let mut padded_generator = vec![0u8; encoded_modulus.len()];

        *padded_generator.last_mut().expect("generator") = 2;

        let length = encoded_modulus.len();
        let scrambling = BigUint::from_bytes_be(&hash(&[
            &pad(&self.a_public, length),
            &pad(&server, length),
        ]));

        if scrambling.bits() == 0 {
            return Err(AuthError::Unexpected(200, "u is zero".into()));
        }

        let multiplier = BigUint::from_bytes_be(&hash(&[&encoded_modulus, &padded_generator]));

        let mut hashed = hash(&[self.password.as_bytes()]);

        if protocol == "s2k_fo" {
            hashed = hashed
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
                .into_bytes();
        }

        let derived = pbkdf2(&hashed, salt, iterations.max(1));
        let password_hash = hash(&[b":", &derived]);
        let exponent = BigUint::from_bytes_be(&hash(&[salt, &password_hash]));
        let verifier = self.g.modpow(&exponent, &self.n);

        let shared_base = (&server + &self.n - (&multiplier * &verifier) % &self.n) % &self.n;
        let shared_exponent = &self.a + &scrambling * &exponent;

        let premaster = shared_base.modpow(&shared_exponent, &self.n);
        let session_key = hash(&[&minimal(&premaster)]);

        let group_hash = hash(&[&encoded_modulus]);
        let generator_hash = hash(&[&padded_generator]);

        let mixed: Vec<u8> = group_hash
            .iter()
            .zip(generator_hash.iter())
            .map(|(a, b)| a ^ b)
            .collect();
        let username_hash = hash(&[self.email.as_bytes()]);

        let m1 = hash(&[
            &mixed,
            &username_hash,
            salt,
            &encoded_client,
            &encoded_server,
            &session_key,
        ]);
        let m2 = hash(&[&encoded_client, &m1, &session_key]);

        use base64::Engine as _;

        let engine = base64::engine::general_purpose::STANDARD;
        Ok(Proof {
            client_public: engine.encode(self.a_public.to_bytes_be()),
            client_proof: engine.encode(&m1),
            server_proof: engine.encode(&m2),
            session_key,
        })
    }
}

fn random_scalar(n: &BigUint) -> BigUint {
    use rand::RngCore as _;

    let bytes = (n.bits() as usize).div_ceil(8);
    let mut buffer = vec![0u8; bytes];

    rand::thread_rng().fill_bytes(&mut buffer);
    BigUint::from_bytes_be(&buffer) % n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&text[index..index + 2], 16).expect("hex"))
            .collect()
    }

    fn server_public() -> Vec<u8> {
        hex(concat!(
            "5b9e8f2f1c0d3b7a4e6f8a9b0c1d2e3f4a5b6c7d8e9f00112233445566778899",
            "aabbccddeeff00112233445566778899aabbccddeeff00112233445566778899",
            "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff",
            "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff",
            "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff",
            "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff",
            "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff",
            "00112233445566778899aabbccddeeff00112233445566778899aabbccddeef001"
        ))
    }

    #[test]
    fn proof_matches_the_reference() {
        let salt = hex("00112233445566778899aabbccddeeff");
        let secret: Vec<u8> = (1u8..=32).collect();
        let client = Client::with_secret("ciao@gmail.com", "albero", &secret);

        let proof = client
            .proof(&salt, &server_public(), 1000, "s2k_fo", None)
            .expect("proof");
        let text = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();

        assert_eq!(
            text(&client.public_minimal()),
            "630acdff5d334462d92a29e0b7fa6e20020f3333292f6d3a640f1c7a76ad9d31".to_string()
                + "7531c57979952e5736c88db118d060dc0539a812b9b0af3b4002380a9f28ae4a"
                + "7c45a896542de05fbcf76a4e7e0739b9a55d5d6c7aba4f1e1b58729a79bc084d"
                + "5ff513eaec33ce978f5bad87e579b5a95fc773198e22697b2eadab9eb94f84cd"
                + "cf1fe94ff09f88d4ca46e968bba443ff71167571f19feb052869bd28d7dabf96"
                + "3b7fe399a1f70e7e08d00e1a3778ed1dddc3325dd09e05d31e774d1fd295c4ab"
                + "fbc613446232004d67cb03d6a034d2ce6ca0a544a0ff5b434b4b4267fa6c6d72"
                + "acbbda2efc1ef1d1fe36d35382b089abe556862aec35b29d3d0cdf359a9cfed3"
        );
        assert_eq!(
            text(&proof.client_proof_bytes()),
            "aae6c5162980058b513aa0c8e865db64fb274ccc3e9b2a46a82de98b8318f7ee"
        );
        assert_eq!(
            text(&proof.server_proof_bytes()),
            "d8494482ec53f265dd7cc854a9c2768a21b3478bae89ffa740d367b5600da277"
        );
    }

    #[test]
    fn a_short_server_value_is_padded_before_scrambling() {
        let salt = hex("00112233445566778899aabbccddeeff");
        let secret: Vec<u8> = (0u8..=255).collect();
        let client = Client::with_secret("ciao@gmail.com", "albero", &secret);

        let proof = client
            .proof(&salt, &[0x5b; 255], 1000, "s2k_fo", None)
            .expect("proof");
        let m1: String = proof
            .client_proof_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();

        assert_eq!(
            m1,
            "b459d4e6abaa03495add328cb93e23e602a58f7048608aa4d897a91ef464a38e"
        );
    }
}
