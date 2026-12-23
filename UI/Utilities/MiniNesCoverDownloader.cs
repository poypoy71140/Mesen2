using Avalonia.Media.Imaging;
using Mesen.Config;
using Mesen.Interop;
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Net;
using System.Net.Http;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;

namespace Mesen.Utilities
{
	/// <summary>
	/// Downloads missing box art from the libretro-thumbnails project.
	/// 
	/// Games are identified with the No-Intro databases (libretro-database project), based on the rom's CRC32.
	/// When the rom is unknown (e.g translations), the game with the most similar title is used instead.
	/// </summary>
	public class MiniNesCoverDownloader
	{
		private const string DatabaseUrl = "https://raw.githubusercontent.com/libretro/libretro-database/master/metadat/no-intro/";
		private const string CoverUrl = "https://raw.githubusercontent.com/libretro-thumbnails/";

		private const int MaxCoverWidth = 400;
		private const int MaxAttemptsPerGame = 6;
		private const int ParallelDownloads = 4;
		private const int DatabaseLifetimeDays = 60;
		private const int RetryDelayDays = 14;
		private const double MinSimilarity = 0.6;

		private static readonly Dictionary<string, string[]> _systems = CreateSystemList();

		private readonly HttpClient _client = new() { Timeout = TimeSpan.FromSeconds(30) };
		private readonly Dictionary<string, List<DatabaseGame>> _databases = new();
		private readonly SemaphoreSlim _databaseLock = new(1);

		private class DatabaseGame
		{
			public string System = "";
			public string Name = "";
			public string FullTitle = "";
			public string MainTitle = "";
			public HashSet<uint> Crc = new();
		}

		public static string AutoCoverFolder => ConfigManager.GetFolder(Path.Combine(MiniNesLibrary.CoverFolder, "Auto"), null, false);
		private static string DatabaseFolder => ConfigManager.GetFolder(Path.Combine(AutoCoverFolder, "Database"), null, false);

		private static Dictionary<string, string[]> CreateSystemList()
		{
			const string nes = "Nintendo - Nintendo Entertainment System";
			const string fds = "Nintendo - Family Computer Disk System";
			const string snes = "Nintendo - Super Nintendo Entertainment System";
			const string gb = "Nintendo - Game Boy";
			const string gbc = "Nintendo - Game Boy Color";
			const string pce = "NEC - PC Engine - TurboGrafx 16";
			const string sgx = "NEC - PC Engine SuperGrafx";
			const string ws = "Bandai - WonderSwan";
			const string wsc = "Bandai - WonderSwan Color";

			//Systems to search for each file type, most likely first
			Dictionary<string, string[]> systems = new(StringComparer.OrdinalIgnoreCase);
			void Add(string[] extensions, params string[] names)
			{
				foreach(string ext in extensions) {
					systems[ext] = names;
				}
			}
			Add(new[] { ".nes", ".unf", ".unif" }, nes, fds);
			Add(new[] { ".fds", ".qd" }, fds, nes);
			Add(new[] { ".sfc", ".smc", ".fig", ".swc" }, snes);
			Add(new[] { ".bs" }, "Nintendo - Satellaview");
			Add(new[] { ".st" }, "Nintendo - Sufami Turbo");
			Add(new[] { ".gb", ".gbx" }, gb, gbc);
			Add(new[] { ".gbc" }, gbc, gb);
			Add(new[] { ".gba" }, "Nintendo - Game Boy Advance");
			Add(new[] { ".sms" }, "Sega - Master System - Mark III");
			Add(new[] { ".gg" }, "Sega - Game Gear");
			Add(new[] { ".sg" }, "Sega - SG-1000");
			Add(new[] { ".col" }, "Coleco - ColecoVision");
			Add(new[] { ".pce" }, pce, sgx);
			Add(new[] { ".sgx" }, sgx, pce);
			Add(new[] { ".ws" }, ws, wsc);
			Add(new[] { ".wsc" }, wsc, ws);
			return systems;
		}

		/// <summary>Downloads the box art of all games in the list, onProgress is called after each game</summary>
		public async Task Run(List<MiniNesGame> games, Action<MiniNesGame, string?> onProgress, CancellationToken cancelToken)
		{
			using SemaphoreSlim slots = new(ParallelDownloads);
			using CancellationTokenSource stop = CancellationTokenSource.CreateLinkedTokenSource(cancelToken);

			async Task ProcessGame(MiniNesGame game)
			{
				try {
					string? file = await Download(game, stop.Token);
					onProgress(game, file);
				} catch(OperationCanceledException) when(stop.IsCancellationRequested) {
					//Cancelled, or another download failed
				} catch(Exception ex) when(ex is HttpRequestException or OperationCanceledException) {
					//No connection, server error, etc. - give up for now, this will be tried again next time
					EmuApi.WriteLogEntry("[UI] Box art download failed: " + ex.Message);
					stop.Cancel();
				} catch(Exception ex) {
					EmuApi.WriteLogEntry("[UI] Box art error (" + game.Name + "): " + ex.Message);
					onProgress(game, null);
				} finally {
					slots.Release();
				}
			}

			List<Task> tasks = new();
			foreach(MiniNesGame game in games) {
				await slots.WaitAsync(CancellationToken.None);
				if(stop.IsCancellationRequested) {
					slots.Release();
					break;
				}
				tasks.Add(ProcessGame(game));
			}
			await Task.WhenAll(tasks);
		}

		public static bool NeedsDownload(MiniNesGame game)
		{
			if(game.CoverFile != null || !_systems.ContainsKey(Path.GetExtension(game.RomPath.FileName))) {
				return false;
			}

			FileInfo marker = new(GetNotFoundMarker(game));
			return !marker.Exists || (DateTime.Now - marker.LastWriteTime).TotalDays > RetryDelayDays;
		}

		private static string GetNotFoundMarker(MiniNesGame game)
		{
			return Path.Combine(AutoCoverFolder, game.Name + ".notfound");
		}

		private async Task<string?> Download(MiniNesGame game, CancellationToken cancelToken)
		{
			//Reading/parsing files can be slow, never run this on the UI thread
			List<DatabaseGame> candidates = await Task.Run(() => FindCandidates(game, cancelToken), cancelToken);

			foreach(DatabaseGame candidate in candidates) {
				byte[]? data = await DownloadCover(candidate, cancelToken);
				if(data == null) {
					continue;
				}

				string file = Path.Combine(AutoCoverFolder, game.Name + ".png");
				try {
					await Task.Run(() => SaveCover(data, file), cancelToken);
					return file;
				} catch(Exception ex) when(ex is not OperationCanceledException) {
					//Invalid image, try the next one
				}
			}

			File.WriteAllText(GetNotFoundMarker(game), "");
			return null;
		}

		private static void SaveCover(byte[] data, string file)
		{
			using MemoryStream stream = new(data);
			Bitmap image = new(stream);
			if(image.PixelSize.Width > MaxCoverWidth) {
				image.Dispose();
				stream.Position = 0;
				image = Bitmap.DecodeToWidth(stream, MaxCoverWidth);
			}

			//Use a temporary file to avoid keeping a partial image if the application is closed
			string tempFile = file + ".tmp";
			image.Save(tempFile);
			image.Dispose();
			File.Move(tempFile, file, true);
		}

		private async Task<byte[]?> DownloadCover(DatabaseGame game, CancellationToken cancelToken)
		{
			//These characters are replaced by underscores in the repository
			string name = Regex.Replace(game.Name, "[&*/:`<>?\\\\|\"]", "_") + ".png";

			for(int i = 0; i < 2; i++) {
				string url = CoverUrl + game.System.Replace(' ', '_') + "/master/Named_Boxarts/" + Uri.EscapeDataString(name);
				byte[]? data = await Get(url, cancelToken);
				if(data == null) {
					return null;
				}

				if(data.Length > 300 || data.Length == 0) {
					return data;
				}

				//Small files are symbolic links, their content is the name of another image
				name = Path.GetFileName(Encoding.UTF8.GetString(data).Trim());
			}
			return null;
		}

		private async Task<byte[]?> Get(string url, CancellationToken cancelToken)
		{
			using HttpResponseMessage response = await _client.GetAsync(url, cancelToken);
			if(response.StatusCode == HttpStatusCode.NotFound) {
				return null;
			}
			response.EnsureSuccessStatusCode();
			return await response.Content.ReadAsByteArrayAsync(cancelToken);
		}

		#region Game identification

		private async Task<List<DatabaseGame>> FindCandidates(MiniNesGame game, CancellationToken cancelToken)
		{
			List<DatabaseGame> databaseGames = new();
			foreach(string system in _systems[Path.GetExtension(game.RomPath.FileName)]) {
				databaseGames.AddRange(await GetDatabase(system, cancelToken));
			}

			uint? crc = GetRomCrc(game.RomPath);
			DatabaseGame? match = crc == null ? null : databaseGames.Find(g => g.Crc.Contains(crc.Value));
			string title = Normalize(match?.Name ?? game.Name);
			string? region = GetRegion(game.Name);

			IEnumerable<(DatabaseGame Game, double Score)> results = databaseGames
				.Select(g => (Game: g, Score: g == match ? 2 : Math.Max(GetSimilarity(title, g.FullTitle), GetSimilarity(title, g.MainTitle) * 0.98)))
				.Where(r => r.Score >= MinSimilarity);

			return results
				.OrderByDescending(r => Math.Round(r.Score, 3))
				.ThenBy(r => region != null && r.Game.Name.Contains(region) ? 0 : 1)
				.ThenBy(r => r.Game.Name.Count(c => c == '(')) //Ignore special versions when possible (e.g re-releases)
				.ThenBy(r => GetRegionPriority(r.Game.Name))
				.Select(r => r.Game)
				.DistinctBy(g => g.System + g.Name)
				.Take(MaxAttemptsPerGame)
				.ToList();
		}

		/// <summary>Returns the region found in the rom's filename, e.g: "Game (U)", "Game (Europe)"</summary>
		private static string? GetRegion(string name)
		{
			Match match = Regex.Match(name, @"\((USA|U|Europe|E|Japan|J|France|F|Germany|G|Spain|S|Italy|I)[\),]");
			return !match.Success ? null : match.Groups[1].Value[0] switch {
				'U' => "USA", 'E' => "Europe", 'J' => "Japan", 'F' => "France", 'G' => "Germany", 'S' => "Spain", _ => "Italy"
			};
		}

		private static int GetRegionPriority(string name)
		{
			if(name.Contains("France")) {
				return 0;
			} else if(name.Contains("Europe") || name.Contains("World")) {
				return 1;
			} else if(name.Contains("USA")) {
				return 2;
			}
			return 3;
		}

		private async Task<List<DatabaseGame>> GetDatabase(string system, CancellationToken cancelToken)
		{
			await _databaseLock.WaitAsync(cancelToken);
			try {
				if(!_databases.TryGetValue(system, out List<DatabaseGame>? games)) {
					FileInfo file = new(Path.Combine(DatabaseFolder, system + ".dat"));
					if(!file.Exists || (DateTime.Now - file.LastWriteTime).TotalDays > DatabaseLifetimeDays) {
						try {
							byte[]? data = await Get(DatabaseUrl + Uri.EscapeDataString(system) + ".dat", cancelToken);
							if(data != null) {
								File.WriteAllBytes(file.FullName, data);
							}
						} catch(HttpRequestException) when(file.Exists) {
							//Keep using the old version
						}
						file.Refresh();
					}

					games = file.Exists ? ParseDatabase(system, File.ReadLines(file.FullName)) : new();
					_databases[system] = games;
				}
				return games;
			} finally {
				_databaseLock.Release();
			}
		}

		private static List<DatabaseGame> ParseDatabase(string system, IEnumerable<string> lines)
		{
			Dictionary<string, DatabaseGame> games = new();
			DatabaseGame? current = null;
			bool inGame = false;
			foreach(string rawLine in lines) {
				string line = rawLine.Trim();
				if(line == "game (") {
					inGame = true;
					current = null;
				} else if(line == ")") {
					inGame = false;
				} else if(inGame && current == null && line.StartsWith("name \"") && line.EndsWith('"')) {
					string name = line.Substring(6, line.Length - 7);
					if(!games.TryGetValue(name, out current)) {
						current = new DatabaseGame() {
							System = system,
							Name = name,
							FullTitle = Normalize(name),
							MainTitle = Normalize(name.Split(" - ")[0])
						};
						games[name] = current;
					}
				} else if(current != null && line.StartsWith("rom (")) {
					Match match = Regex.Match(line, " crc ([0-9A-Fa-f]{8})");
					if(match.Success) {
						current.Crc.Add(uint.Parse(match.Groups[1].Value, NumberStyles.HexNumber));
					}
				}
			}
			return games.Values.ToList();
		}

		/// <summary>Converts a name to a list of words without tags, accents, punctuation, or articles</summary>
		public static string Normalize(string name)
		{
			name = Regex.Replace(name, @"[\(\[][^\)\]]*[\)\]]", " ");
			name = Regex.Replace(name, @"(\p{Ll})(\p{Lu})", "$1 $2"); //SuperMario -> Super Mario
			name = name.Replace("'", "").Replace("&", " and ");

			StringBuilder text = new();
			foreach(char c in name.Normalize(NormalizationForm.FormD)) {
				if(CharUnicodeInfo.GetUnicodeCategory(c) != UnicodeCategory.NonSpacingMark) {
					text.Append(char.IsLetterOrDigit(c) ? char.ToLowerInvariant(c) : ' ');
				}
			}

			List<string> words = new();
			foreach(string word in text.ToString().Split(' ', StringSplitOptions.RemoveEmptyEntries)) {
				switch(word) {
					case "the": case "a": case "an": case "of": case "and": break;
					case "1": case "i": break; //"Some Game 1" is the same as "Some Game"
					case "fr": case "fra": case "french": case "francais": case "vf": case "trad": case "usa": case "eur": case "jap": break;
					case "ii": words.Add("2"); break;
					case "iii": words.Add("3"); break;
					case "iv": words.Add("4"); break;
					case "v": words.Add("5"); break;
					case "vi": words.Add("6"); break;
					case "bros": case "brothers": words.Add("bros"); break;
					default: words.Add(word); break;
				}
			}
			return string.Join(' ', words);
		}

		/// <summary>Returns a value between 0 (different games) and 1 (same title)</summary>
		public static double GetSimilarity(string a, string b)
		{
			if(a.Length == 0 || b.Length == 0) {
				return 0;
			} else if(a == b || a.Replace(" ", "") == b.Replace(" ", "")) {
				return 1;
			}

			string[] wordsA = a.Split(' ');
			string[] wordsB = b.Split(' ');

			//Sequels are different games (e.g "Some Game 2" and "Some Game 3")
			if(!wordsA.Where(w => char.IsDigit(w[0])).ToHashSet().SetEquals(wordsB.Where(w => char.IsDigit(w[0])))) {
				return 0;
			}

			int common = wordsA.Distinct().Count(w => wordsB.Contains(w));
			return 2.0 * common / (wordsA.Length + wordsB.Length) * 0.95;
		}

		private static uint? GetRomCrc(ResourcePath romPath)
		{
			try {
				if(romPath.Compressed) {
					if(Path.GetExtension(romPath.Path).ToLowerInvariant() != ".zip") {
						return null;
					}
					using FileStream? zipStream = FileHelper.OpenRead(romPath.Path);
					if(zipStream == null) {
						return null;
					}
					using ZipArchive zip = new(zipStream);
					return zip.GetEntry(romPath.InnerFile)?.Crc32;
				}

				FileInfo file = new(romPath.Path);
				return file.Exists && file.Length < 64 * 1024 * 1024 ? Crc32(File.ReadAllBytes(romPath.Path)) : null;
			} catch(Exception ex) when(ex is IOException or UnauthorizedAccessException or InvalidDataException) {
				return null;
			}
		}

		private static uint Crc32(byte[] data)
		{
			uint[] table = new uint[256];
			for(uint i = 0; i < 256; i++) {
				uint value = i;
				for(int j = 0; j < 8; j++) {
					value = (value & 1) != 0 ? (value >> 1) ^ 0xEDB88320 : value >> 1;
				}
				table[i] = value;
			}

			uint crc = 0xFFFFFFFF;
			foreach(byte b in data) {
				crc = (crc >> 8) ^ table[(crc ^ b) & 0xFF];
			}
			return crc ^ 0xFFFFFFFF;
		}

		#endregion
	}
}
