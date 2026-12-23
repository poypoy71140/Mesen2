using Avalonia.Threading;
using Mesen.Config;
using Mesen.Interop;
using Mesen.Utilities;
using ReactiveUI.Fody.Helpers;
using System;
using System.Collections.Generic;
using System.Linq;
using System.Threading.Tasks;

namespace Mesen.ViewModels
{
	public class MiniNesViewModel : ViewModelBase
	{
		private int _refreshId = 0;

		[Reactive] public List<MiniNesGame> Games { get; private set; } = new();
		[Reactive] public bool IsLoading { get; private set; } = true;

		/// <summary>Name of the game that should be selected when the list of games is updated</summary>
		public string? SelectedGame { get; set; }

		public void Refresh()
		{
			int refreshId = ++_refreshId;
			IsLoading = Games.Count == 0;
			Task.Run(() => {
				//Can be slow (e.g network drives, large folders), avoid blocking the UI
				List<MiniNesGame> games;
				try {
					games = MiniNesLibrary.LoadGames();
				} catch(Exception ex) {
					EmuApi.WriteLogEntry("[UI] Could not load game list: " + ex.Message);
					games = new();
				}

				Dispatcher.UIThread.Post(() => {
					if(refreshId == _refreshId) {
						SelectedGame ??= games.Where(g => g.SessionFile != null).MaxBy(g => g.LastPlayed)?.Name;
						IsLoading = false;
						Games = Sort(games);
					}
				});
			});
		}

		public void ToggleSort()
		{
			PreferencesConfig cfg = ConfigManager.Config.Preferences;
			cfg.MiniNesSortByDate = !cfg.MiniNesSortByDate;
			Games = Sort(Games);
		}

		private static List<MiniNesGame> Sort(List<MiniNesGame> games)
		{
			IEnumerable<MiniNesGame> sorted = games.OrderBy(g => g.Title, StringComparer.CurrentCultureIgnoreCase);
			if(ConfigManager.Config.Preferences.MiniNesSortByDate) {
				sorted = sorted.OrderByDescending(g => g.LastPlayed);
			}
			return sorted.ToList();
		}

		public void Play(MiniNesGame game)
		{
			SelectedGame = game.Name;
			LoadRomHelper.LoadRom(game.RomPath, game.PatchPath);
		}

		public void ResumeSession(MiniNesGame game)
		{
			if(game.SessionFile != null) {
				SelectedGame = game.Name;
				LoadRomHelper.LoadRecentGame(game.SessionFile, true);
			}
		}

		public void ResumeSuspendPoint(MiniNesGame game, int index)
		{
			SelectedGame = game.Name;
			LoadRomHelper.LoadRom(game.RomPath, game.PatchPath, game.GetSuspendPointFile(index));
		}

		public async void SelectGameFolder()
		{
			string? folder = await FileDialogHelper.OpenFolder(null);
			if(folder != null) {
				PreferencesConfig cfg = ConfigManager.Config.Preferences;
				cfg.GameFolder = folder;
				cfg.OverrideGameFolder = true;
				ConfigManager.Config.Save();
				EmuApi.AddKnownGameFolder(folder);
				Refresh();
			}
		}
	}
}
