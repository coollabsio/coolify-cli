package application

import (
	"fmt"

	"github.com/spf13/cobra"

	"github.com/coollabsio/coolify-cli/internal/cli"
	"github.com/coollabsio/coolify-cli/internal/models"
	"github.com/coollabsio/coolify-cli/internal/output"
	"github.com/coollabsio/coolify-cli/internal/service"
)

func NewListCommand() *cobra.Command {
	return &cobra.Command{
		Use:   "list",
		Short: "List all applications",
		Long:  `List all applications in Coolify.`,
		RunE: func(cmd *cobra.Command, _ []string) error {
			ctx := cmd.Context()

			client, err := cli.GetAPIClient(cmd)
			if err != nil {
				return fmt.Errorf("failed to get API client: %w", err)
			}

			appSvc := service.NewApplicationService(client)
			apps, err := appSvc.List(ctx)
			if err != nil {
				return fmt.Errorf("failed to list applications: %w", err)
			}

			format, _ := cmd.Flags().GetString("format")
			showSensitive, _ := cmd.Flags().GetBool("show-sensitive")

			// For JSON/pretty formats, return the full application structure
			if format != output.FormatTable {
				formatter, err := output.NewFormatter(format, output.Options{
					ShowSensitive: showSensitive,
				})
				if err != nil {
					return err
				}
				return formatter.Format(apps)
			}

			// For table format, convert to simplified rows
			var rows []models.ApplicationListItem
			for _, app := range apps {
				rows = append(rows, models.ApplicationListItem{
					UUID:        app.UUID,
					Name:        app.Name,
					Description: app.Description,
					Status:      app.Status,
					GitBranch:   app.GitBranch,
					FQDN:        listDomains(app),
				})
			}

			formatter, err := output.NewFormatter(format, output.Options{
				ShowSensitive: showSensitive,
			})
			if err != nil {
				return err
			}

			return formatter.Format(rows)
		},
	}
}

// listDomains is what the fqdn column shows: the application's fqdn, or for a
// Docker Compose application (whose fqdn is empty) its services' domains.
func listDomains(app models.Application) *string {
	if app.FQDN != nil && *app.FQDN != "" {
		return app.FQDN
	}
	if len(app.DockerComposeDomains) == 0 {
		return app.FQDN
	}
	domains := app.DockerComposeDomains.String()
	return &domains
}
