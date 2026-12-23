using Avalonia.Media.Imaging;
using Avalonia.Threading;
using Mesen.Interop;
using Mesen.Utilities;
using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Threading.Tasks;

namespace Mesen.Controls
{
	/// <summary>
	/// Loads the images used by the Mini NES home screen in the background, and keeps the most recently used ones in memory.
	/// Must only be used from the UI thread.
	/// </summary>
	public class MiniNesImageCache
	{
		private const int MaxImageCount = 150;
		private const int MaxImageWidth = 400;

		private class CacheEntry
		{
			public Bitmap? Image;
			public long LastUsed;
		}

		private readonly Dictionary<string, CacheEntry> _entries = new();
		private readonly Action _onImageLoaded;
		private long _useCounter = 0;

		public MiniNesImageCache(Action onImageLoaded)
		{
			_onImageLoaded = onImageLoaded;
		}

		/// <summary>Returns the image, or null if it's not available (yet)</summary>
		public Bitmap? Get(string? file)
		{
			if(file == null) {
				return null;
			}

			if(!_entries.TryGetValue(file, out CacheEntry? entry)) {
				entry = new CacheEntry();
				_entries[file] = entry;
				Load(file, entry);
				RemoveOldEntries();
			}
			entry.LastUsed = ++_useCounter;
			return entry.Image;
		}

		public void Invalidate(string file)
		{
			_entries.Remove(file);
		}

		public void Clear()
		{
			//Images are not disposed here because they could still be in use by the renderer, let the GC handle it
			_entries.Clear();
		}

		private void RemoveOldEntries()
		{
			if(_entries.Count > MaxImageCount) {
				foreach(string key in _entries.OrderBy(e => e.Value.LastUsed).Take(MaxImageCount / 5).Select(e => e.Key).ToList()) {
					_entries.Remove(key);
				}
			}
		}

		private void Load(string file, CacheEntry entry)
		{
			Task.Run(() => {
				Bitmap? image = null;
				try {
					image = LoadImage(file);
				} catch {
					//Invalid or missing file, keep using the default image
				}

				if(image != null) {
					Dispatcher.UIThread.Post(() => {
						entry.Image = image;
						_onImageLoaded();
					});
				}
			});
		}

		public static Bitmap? LoadImage(string file)
		{
			string ext = Path.GetExtension(file).ToLowerInvariant();
			if(ext == "." + FileDialogHelper.MesenSaveStateExt) {
				return EmuApi.GetSaveStatePreview(file);
			}

			using FileStream? stream = FileHelper.OpenRead(file);
			if(stream == null) {
				return null;
			}

			using MemoryStream data = new();
			if(ext == ".rgd") {
				using ZipArchive zip = new(stream);
				using Stream? screenshot = zip.GetEntry("Screenshot.png")?.Open();
				if(screenshot == null) {
					return null;
				}
				screenshot.CopyTo(data);
			} else {
				stream.CopyTo(data);
			}

			data.Position = 0;
			Bitmap image = new(data);
			if(image.PixelSize.Width > MaxImageWidth) {
				//Reduce the size of large images (e.g scanned box art) to limit memory usage
				image.Dispose();
				data.Position = 0;
				image = Bitmap.DecodeToWidth(data, MaxImageWidth);
			}
			return image;
		}
	}
}
