using Mesen.Config;
using Mesen.GUI.Utilities;
using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Text.RegularExpressions;

namespace Mesen.Utilities
{
	/// <summary>
	/// Builds the list of games displayed by the Mini NES home screen: every game that was played before,
	/// plus every rom found in the game folder selected by the user.
	/// </summary>
	public static class MiniNesLibrary
	{
		private const int MaxGameCount = 3000;
		private const int MaxFolderDepth = 4;

		public static readonly string[] CoverExtensions = { ".png", ".jpg", ".jpeg", ".webp", ".bmp" };

		public static string CoverFolder => ConfigManager.GetFolder(Path.Combine(ConfigManager.HomeFolder, "Covers"), null, false);

		public static List<MiniNesGame> LoadGames()
		{
			Dictionary<string, MiniNesGame> games = new(StringComparer.OrdinalIgnoreCase);

			AddPlayedGames(games);
			AddRecentFiles(games);

			PreferencesConfig cfg = ConfigManager.Config.Preferences;
			if(cfg.OverrideGameFolder && Directory.Exists(cfg.GameFolder)) {
				AddGameFolder(games, cfg.GameFolder);
			}

			foreach(MiniNesGame game in games.Values) {
				game.CoverFile = FindCover(game);
				game.UpdateSuspendPoints();
			}

			return games.Values.ToList();
		}

		private static void AddPlayedGames(Dictionary<string, MiniNesGame> games)
		{
			foreach(string file in Directory.GetFiles(ConfigManager.RecentGamesFolder, "*.rgd")) {
				try {
					using FileStream? stream = FileHelper.OpenRead(file);
					if(stream == null) {
						continue;
					}

					using ZipArchive zip = new(stream);
					ZipArchiveEntry? entry = zip.GetEntry("RomInfo.txt");
					if(entry == null) {
						continue;
					}

					//Format: rom name, rom path, patch path
					using StreamReader reader = new(entry.Open());
					reader.ReadLine();
					string? romPath = reader.ReadLine();
					string? patchPath = reader.ReadLine();
					if(string.IsNullOrWhiteSpace(romPath)) {
						continue;
					}

					string name = Path.GetFileNameWithoutExtension(file);
					games[name] = new MiniNesGame(name, romPath) {
						PatchPath = string.IsNullOrWhiteSpace(patchPath) ? (ResourcePath?)null : patchPath,
						SessionFile = file,
						LastPlayed = File.GetLastWriteTime(file)
					};
				} catch {
					//Ignore invalid files
				}
			}
		}

		private static void AddRecentFiles(Dictionary<string, MiniNesGame> games)
		{
			foreach(RecentItem item in ConfigManager.Config.RecentFiles.Items.ToArray()) {
				if(FolderHelper.IsRomFile(item.RomFile.FileName) && item.RomFile.Exists) {
					string name = Path.GetFileNameWithoutExtension(item.RomFile.FileName);
					games.TryAdd(name, new MiniNesGame(name, item.RomFile) { PatchPath = item.PatchFile });
				}
			}
		}

		private static void AddGameFolder(Dictionary<string, MiniNesGame> games, string folder)
		{
			EnumerationOptions options = new() {
				RecurseSubdirectories = true,
				MaxRecursionDepth = MaxFolderDepth,
				IgnoreInaccessible = true
			};

			try {
				foreach(string file in Directory.EnumerateFiles(folder, "*", options)) {
					if(games.Count >= MaxGameCount) {
						return;
					}

					ResourcePath? romPath = null;
					if(FolderHelper.IsRomFile(file)) {
						romPath = file;
					} else if(FolderHelper.IsArchiveFile(file)) {
						romPath = GetArchiveRom(file);
					}

					if(romPath != null) {
						string name = Path.GetFileNameWithoutExtension(romPath.Value.FileName);
						games.TryAdd(name, new MiniNesGame(name, romPath.Value));
					}
				}
			} catch(IOException) {
				//Folder became unavailable (e.g removable drive), keep what was found so far
			}
		}

		private static ResourcePath? GetArchiveRom(string file)
		{
			try {
				List<ArchiveRomEntry> roms = ArchiveHelper.GetArchiveRomList(file);
				if(roms.Count == 1) {
					return new ResourcePath() { Path = file, InnerFile = roms[0].Filename, InnerFileIndex = roms[0].IsUtf8 ? 0 : 1 };
				} else if(roms.Count > 1) {
					//Contains multiple games, the user will be asked to select one when the archive is opened
					return file;
				}
			} catch {
				//Ignore invalid archives
			}
			return null;
		}

		private static string? FindCover(MiniNesGame game)
		{
			string[] folders = {
				CoverFolder,
				Path.Combine(game.RomPath.Folder, "Covers"),
				game.RomPath.Folder,
				MiniNesCoverDownloader.AutoCoverFolder
			};

			foreach(string folder in folders) {
				foreach(string ext in CoverExtensions) {
					string file = Path.Combine(folder, game.Name + ext);
					if(File.Exists(file)) {
						return file;
					}
				}
			}
			return null;
		}

		/// <summary>Copies an image to the cover folder and uses it as the game's box art</summary>
		public static void SetCover(MiniNesGame game, string imageFile)
		{
			string target = Path.Combine(CoverFolder, game.Name + Path.GetExtension(imageFile).ToLowerInvariant());
			if(Path.GetFullPath(imageFile) != Path.GetFullPath(target)) {
				File.Copy(imageFile, target, true);
				foreach(string ext in CoverExtensions) {
					string oldFile = Path.Combine(CoverFolder, game.Name + ext);
					if(oldFile != target && File.Exists(oldFile)) {
						File.Delete(oldFile);
					}
				}
			}
			game.CoverFile = target;
		}

		public static bool IsImageFile(string file)
		{
			return CoverExtensions.Contains(Path.GetExtension(file).ToLowerInvariant());
		}
	}

	public class MiniNesGame
	{
		public const int SuspendPointCount = 4;

		private readonly bool[] _suspendPoints = new bool[SuspendPointCount];

		/// <summary>Name of the rom file, without its extension - used by the core to name save states</summary>
		public string Name { get; }
		public string Title { get; }
		public ResourcePath RomPath { get; }
		public ResourcePath? PatchPath { get; init; }

		/// <summary>File containing the state of the last session (null if the game was never played)</summary>
		public string? SessionFile { get; init; }
		public DateTime LastPlayed { get; init; }
		public string? CoverFile { get; set; }

		public MiniNesGame(string name, ResourcePath romPath)
		{
			Name = name;
			RomPath = romPath;
			Title = GetTitle(name);
		}

		private static string GetTitle(string name)
		{
			//Remove tags, e.g: "Some Game, The (USA) (Rev 1) [!]" -> "The Some Game"
			string title = Regex.Replace(name, @"\s*[\(\[][^\)\]]*[\)\]]", "").Replace('_', ' ').Trim();
			Match match = Regex.Match(title, @"^(.*?), (The|A|An|Les|Le|La)\b(.*)$");
			if(match.Success) {
				title = match.Groups[2].Value + " " + match.Groups[1].Value + match.Groups[3].Value;
			}
			return title.Length > 0 ? title : name;
		}

		public string GetSuspendPointFile(int index)
		{
			return Path.Combine(ConfigManager.SaveStateFolder, Name + "_" + (index + 1) + "." + FileDialogHelper.MesenSaveStateExt);
		}

		public bool HasSuspendPoint(int index)
		{
			return _suspendPoints[index];
		}

		public void UpdateSuspendPoints()
		{
			for(int i = 0; i < SuspendPointCount; i++) {
				_suspendPoints[i] = File.Exists(GetSuspendPointFile(i));
			}
		}

		/// <summary>Stores the state of the last session in one of the suspend points</summary>
		public bool SaveSessionToSuspendPoint(int index)
		{
			if(SessionFile == null) {
				return false;
			}

			try {
				using FileStream? stream = FileHelper.OpenRead(SessionFile);
				if(stream == null) {
					return false;
				}

				using ZipArchive zip = new(stream);
				ZipArchiveEntry? entry = zip.GetEntry("Savestate.mss");
				if(entry == null) {
					return false;
				}
				entry.ExtractToFile(GetSuspendPointFile(index), true);
				_suspendPoints[index] = true;
				return true;
			} catch {
				return false;
			}
		}
	}
}
