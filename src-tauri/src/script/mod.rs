pub(crate) mod dialog;
pub(crate) mod scheduler;
pub(crate) mod storage;

use std::{fs, io, path::{Component, Path}};
use serde::{de::DeserializeOwned, Serialize};

fn read_json<T: DeserializeOwned + Default>(path: &Path) -> crate::Result<T> {
    match fs::File::open(path) {
        Ok(file) => Ok(serde_json::from_reader(io::BufReader::new(file))?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(error.into()),
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> crate::Result<()> {
    let parent = path.parent().ok_or("Missing data directory")?;
    fs::create_dir_all(parent)?;
    let file = tempfile::NamedTempFile::new_in(parent)?;
    let mut output = io::BufWriter::new(file.as_file());
    serde_json::to_writer(&mut output, value)?;
    use io::Write;
    output.flush()?;
    drop(output);
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

fn valid_script_id(id: &str) -> bool {
    !id.contains('\\') && id.split('/').count() <= crate::MAX_SCRIPT_DIRECTORY_DEPTH + 1
        && id.split('/').all(|part| !part.is_empty() && part != "." && part != ".."
            && !part.contains(':') && !part.ends_with(['.', ' '])
            && matches!(Path::new(part).components().next(), Some(Component::Normal(_))))
        && Path::new(id).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("js"))
}
