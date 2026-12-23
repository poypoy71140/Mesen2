using Mesen.Config;
using System.Globalization;

namespace Mesen.Utilities
{
	/// <summary>Text displayed on the Mini NES home screen (available in English and French)</summary>
	public static class MiniNesText
	{
		public static bool IsFrench => ConfigManager.Config.Preferences.MiniNesLanguage switch {
			MiniNesLanguage.French => true,
			MiniNesLanguage.English => false,
			_ => CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "fr"
		};

		private static string Get(string english, string french)
		{
			return IsFrench ? french : english;
		}

		public static string Display => Get("DISPLAY", "AFFICHAGE");
		public static string Options => Get("OPTIONS", "OPTIONS");
		public static string GameFolder => Get("GAME FOLDER", "DOSSIER DE JEUX");
		public static string OpenGame => Get("OPEN A GAME", "OUVRIR UN JEU");
		public static string Language => Get("LANGUAGE: ENGLISH", "LANGUE : FRANÇAIS");
		public static string Speedrun(bool enabled) => Get("SPEEDRUN: ", "SPEEDRUN : ") + (enabled ? Get("ON", "OUI") : Get("OFF", "NON"));
		public static string ClassicMenu => Get("MESEN MENU", "MENU MESEN");

		public static string DisplayCrt => Get("CRT FILTER", "FILTRE CRT");
		public static string DisplayCrtInfo => Get("Like an old TV", "Comme une vieille télé");
		public static string Display43 => "4:3";
		public static string Display43Info => Get("Shape of the original TV", "Format télé d'origine");
		public static string DisplayPixel => Get("PIXEL PERFECT", "PIXEL PARFAIT");
		public static string DisplayPixelInfo => Get("Perfectly square pixels", "Pixels bien carrés");

		public static string DisplayZoom => Get("16:9 ZOOM", "16:9 ZOOM");
		public static string DisplayZoomInfo => Get("Fills the screen, no stretching", "Plein écran sans étirer");
		public static string Frame => Get("SIDE FRAME", "CADRE SUR LES CÔTÉS");
		public static string FrameInfo(bool enabled) => enabled ? Get("Enabled", "Activé") : Get("Disabled", "Désactivé");

		public static string Covers(int done, int total) => Get("Box art ", "Jaquettes ") + done + "/" + total;

		public static string Play => Get("Play", "Jouer");
		public static string Select => Get("Select", "Choisir");
		public static string Resume => Get("Resume", "Reprendre");
		public static string Back => Get("Back", "Retour");
		public static string Menu => Get("Menu", "Menu");
		public static string SuspendPoints => Get("Saves", "Sauvegardes");
		public static string StoreSession => Get("Store last game", "Ranger la partie");
		public static string SortByName => Get("Sort by title", "Tri par titre");
		public static string SortByDate => Get("Sort by date", "Tri par date");

		public static string SuspendPointList => Get("SUSPEND POINTS", "POINTS DE SAUVEGARDE");
		public static string LastSession => Get("Last game", "Dernière");
		public static string Empty => Get("EMPTY", "VIDE");
		public static string Saved(int slot) => Get("Saved in slot ", "Partie rangée dans la case ") + slot;
		public static string ConfirmOverwrite => Get("Press again to replace this save", "Appuie encore pour remplacer");
		public static string NoSession => Get("Play this game first", "Joue d'abord à ce jeu");
		public static string SaveFailed => Get("Could not save", "Sauvegarde impossible");
		public static string CoverSaved => Get("Box art updated", "Jaquette mise à jour");
		public static string CoverFailed => Get("Could not use this image", "Image inutilisable");

		public static string Loading => Get("LOADING...", "CHARGEMENT...");
		public static string NoGames => Get("NO GAMES YET", "AUCUN JEU");
		public static string NoGamesInfo => Get("Choose the folder that contains your games", "Choisis le dossier qui contient tes jeux");
		public static string ChooseFolder => Get("Choose", "Choisir");
	}
}
