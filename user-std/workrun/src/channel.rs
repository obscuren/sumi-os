//! Transfer one message, with at most one handle. Keep the memory object's
//! writable handle on the sending side only until the read-only one exists.

use std::os::sumi::handle::{AsRawHandle, FromRawHandle, IntoRawHandle, OwnedHandle};
use sumi_abi::{HANDLE_KIND_MEMORY, rights};
use sumi_rt::{
    Error, Handle, MsgInfo, channel_read_blocking, channel_write, handle_duplicate, handle_info,
    vmo_create, vmo_read, vmo_write,
};

use crate::wire::{MAX, ROWS_MAX};

pub(crate) fn raw(handle: &OwnedHandle) -> Handle {
    Handle(handle.as_raw_handle())
}

/// For fresh handles received from a successful system call.
pub(crate) fn own(handle: Handle) -> OwnedHandle {
    // SAFETY: all callers pass a fresh handle and relinquish ownership here.
    unsafe { OwnedHandle::from_raw_handle(handle.0) }
}

pub(crate) fn send(to: &OwnedHandle, msg: &[u8], handle: OwnedHandle) -> Result<(), Error> {
    channel_write(raw(to), msg, &[raw(&handle)])?;
    let _ = handle.into_raw_handle();
    Ok(())
}

pub(crate) fn receive(from: &OwnedHandle) -> Result<(Vec<u8>, Option<OwnedHandle>), Error> {
    let mut info = MsgInfo::default();
    let mut handles = [Handle(0)];
    let mut bytes = vec![0; MAX];
    channel_read_blocking(raw(from), &mut bytes, &mut handles, &mut info)?;
    bytes.truncate(info.bytes as usize);
    Ok((bytes, (info.handles == 1).then(|| own(handles[0]))))
}

const READ_ONLY: u32 = rights::READ | rights::TRANSFER;

pub(crate) fn object(data: &[u8]) -> Result<OwnedHandle, Error> {
    if data.len() as u64 > ROWS_MAX {
        return Err(Error::Invalid);
    }
    let h = own(vmo_create(data.len().max(1) as u64)?);
    if !data.is_empty() {
        vmo_write(raw(&h), 0, data)?;
    }
    Ok(own(handle_duplicate(raw(&h), READ_ONLY)?))
}

pub(crate) fn read(h: OwnedHandle, bytes: u64) -> Result<Vec<u8>, Error> {
    let info = handle_info(raw(&h))?;
    if info.kind != HANDLE_KIND_MEMORY || info.rights != READ_ONLY || bytes > ROWS_MAX {
        return Err(Error::Invalid);
    }
    let mut data = vec![0; bytes as usize];
    if bytes != 0 {
        vmo_read(raw(&h), 0, &mut data)?;
    }
    Ok(data)
}
