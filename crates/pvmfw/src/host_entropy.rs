//! Entropy derived from the host's /chosen/rng-seed, for hypervisors that
//! offer protected VMs no SMCCC TRNG.
//!
//! The host chooses the seed, so it can predict everything drawn from it:
//! instance.img AES-GCM nonces, the guest KASLR seed and any salt pvmfw
//! generates. Development only.

use bssl_avf::Digester;
use libfdt::Fdt;
use log::warn;
use spin::Mutex;
use vmbase::rand;

const LABEL: &[u8] = b"pvmfw host entropy";

struct State {
    key: [u8; 64],
    counter: u64,
    warned: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Registers the fallback if the DT carries a seed. Returns whether it did.
pub fn init(fdt: &Fdt) -> libfdt::Result<bool> {
    let Some(seed) = fdt.chosen()?.map(|c| c.getprop(c"rng-seed")).transpose()?.flatten() else {
        return Ok(false);
    };
    let Ok(key) = Digester::sha512().digest(&[LABEL, seed].concat()) else {
        return Ok(false);
    };
    *STATE.lock() = Some(State { key: key.try_into().unwrap(), counter: 0, warned: false });
    rand::set_fallback(fill);
    if rand::fixed_stack_canary() {
        warn!("No TRNG, booted with a fixed stack canary");
    }
    Ok(true)
}

fn fill(buf: &mut [u8]) -> rand::Result<()> {
    let mut state = STATE.lock();
    let state = state.as_mut().ok_or(rand::Error::NoEntropySource)?;
    if !state.warned {
        warn!("No TRNG, using host-chosen /chosen/rng-seed as entropy");
        state.warned = true;
    }
    for chunk in buf.chunks_mut(64) {
        let block = Digester::sha512()
            .digest(&[&state.key[..], &state.counter.to_le_bytes()].concat())
            .map_err(|_| rand::Error::NoEntropySource)?;
        state.counter += 1;
        chunk.copy_from_slice(&block[..chunk.len()]);
    }
    Ok(())
}
